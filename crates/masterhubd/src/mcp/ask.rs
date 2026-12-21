//! The `ask` tool: show a question on the dial and its choices on the top row of keys, and wait
//! for a press. It has no timeout of its own: the question stays up until a key or the dial is
//! pressed, or `poll` ends it (the agent's client answered the same question, cancelled the call
//! or went away). It takes the keys with a live-surface claim on its own connection, so the
//! profile's keys come back as soon as it returns or the process ends.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use interprocess::local_socket::Stream;
use interprocess::local_socket::traits::Stream as _;
use masterhub_core::config::{Color, Face};
use masterhub_core::ipc::{ClaimState, Controls, DisplayImage, Event, ModuleState, Request, RequestMsg, Response, ServerMsg, TARGET_DIAL, write_line};
use masterhub_core::render::{DIAL_SIZE, KEY_SIZE, LiveData, Renderer};

/// Colours for choices that name none.
const PALETTE: [&str; 5] = ["#1f6feb", "#2da44e", "#cf222e", "#8250df", "#bf8700"];
/// Above every ordinary claim, so the question is in front; see [`priority`].
const PRIORITY: i32 = 1_000_000;
const QUESTION_NAME: &str = "Agent question";
const QUESTION_PROGRAM: &str = "OpenMasterHUB MCP";
/// hox-commander prompts (`crate::hoxc`) ask the same way.
pub const HOXC_PROGRAM: &str = "OpenMasterHUB hoxc";
pub const MAX_CHOICES: usize = 5;
/// Longer questions cannot fit the dial, and wrapping them on every redraw is slow.
pub const MAX_QUESTION: usize = 300;

/// One question for [`super::Hub::ask`].
pub struct Ask {
    pub question: String,
    /// Label and key colour, top row from the left.
    pub choices: Vec<(String, Color)>,
    pub font: Option<PathBuf>,
    /// The name of the session that asks, shown above the question.
    pub from: Option<String>,
    /// The dial's ring: the config's `attention` colour.
    pub ring: Color,
    /// Who asks, for the claim ([`QUESTION_PROGRAM`] or [`HOXC_PROGRAM`]).
    pub program: &'static str,
}

/// How an ask ended.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Chose(String),
    /// The dial was pressed, or the client's form declined: answer in the chat instead.
    Dismissed,
    /// Neither the hardware nor a client form can take an answer.
    Unavailable,
    /// The agent cancelled the call or went away.
    Cancelled,
}

impl Ask {
    pub fn new(question: String, choices: Vec<(String, Option<Color>)>, font: Option<PathBuf>) -> Result<Self> {
        ensure!(!question.trim().is_empty(), "question is empty");
        ensure!(question.chars().count() <= MAX_QUESTION, "the question is too long for the dial; keep it under {MAX_QUESTION} characters");
        ensure!((1..=MAX_CHOICES).contains(&choices.len()), "give 1 to {MAX_CHOICES} choices");
        let mut labels = std::collections::HashSet::new();
        let choices = choices
            .into_iter()
            .enumerate()
            .map(|(i, (label, color))| {
                ensure!(!label.trim().is_empty(), "choice {i} has no label");
                ensure!(labels.insert(label.trim().to_owned()), "choice {i} repeats a label");
                Ok((label, color.unwrap_or_else(|| Color::parse(PALETTE[i]).expect("palette colour"))))
            })
            .collect::<Result<_>>()?;
        Ok(Self { question, choices, font, from: None, ring: Color::parse("#ff4000").expect("colour"), program: QUESTION_PROGRAM })
    }
}

/// How often [`run`] calls `waiting`, e.g. to send the client a progress notification.
pub const TICK: Duration = Duration::from_secs(10);

/// Ask on the hub. `poll` is called while waiting and ends the ask with its answer; `waiting`
/// is called every [`TICK`].
pub fn run(ask: &Ask, poll: &dyn Fn() -> Option<Answer>, waiting: &dyn Fn()) -> Result<Answer> {
    let stream = Stream::connect(masterhub_core::ipc::socket_name()?).context("the masterhubd service is not running")?;
    let (recv, mut send) = stream.split();
    let (tx, rx) = channel();
    // Ends at the first message after `rx` is dropped (the release's own answer), closing the
    // connection; the service then drops anything this connection still holds.
    std::thread::spawn(move || {
        for line in BufReader::new(recv).lines() {
            let Ok(line) = line else { break };
            if let Ok(msg) = serde_json::from_str::<ServerMsg>(&line)
                && tx.send(msg).is_err()
            {
                break;
            }
        }
    });
    let mut conn = Conn { send: &mut send, rx, kept: VecDeque::new(), next: 1 };
    let r = conn.call(Request::Claim {
        name: QUESTION_NAME.into(),
        controls: question_controls(),
        apps: Vec::new(),
        priority: priority(),
        program: Some(ask.program.into()),
    })?;
    let claim = r["claim"].as_u64().ok_or_else(|| anyhow!("the service gave no claim id"))?;
    // Subscribe before checking the snapshot so a disconnect cannot be missed.
    let answer = (|| {
        let modules: Vec<ModuleState> = serde_json::from_value(conn.call(Request::GetModules)?)?;
        ensure!(can_present(&modules), "ask needs both a keypad and a dial");
        wait(&mut conn, ask, claim, poll, waiting)
    })();
    let _ = conn.call(Request::Release { claim });
    answer
}

fn can_present(modules: &[ModuleState]) -> bool {
    let available = |kind: &str| modules.iter().any(|m| m.kind == kind && !m.needs_replug);
    available("keypad") && available("dial")
}

fn question_controls() -> Controls {
    Controls { keys: (0..MAX_CHOICES as u8).collect(), dial: true, ..Default::default() }
}

pub(crate) fn is_question(name: &str, program: Option<&str>) -> bool {
    name == QUESTION_NAME && (program == Some(QUESTION_PROGRAM) || program == Some(HOXC_PROGRAM))
}

pub(crate) fn claim_priority(name: &str, program: Option<&str>, priority: i32, claim: u64) -> i32 {
    if is_question(name, program) && priority >= PRIORITY {
        i32::MAX - claim.min((i32::MAX - PRIORITY) as u64) as i32
    } else {
        priority
    }
}

/// Fallback for older services that do not order questions by claim id.
fn priority() -> i32 {
    priority_at(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64 / 100))
}

/// [`priority`] at `tenths` of a second since the Unix epoch: counts down from `i32::MAX` in
/// 2026, and stays above [`PRIORITY`] for about 6 years; after that the newer question wins.
fn priority_at(tenths: u64) -> i32 {
    let since = i64::try_from(tenths).unwrap_or(i64::MAX).saturating_sub(17_800_000_000);
    let room = i64::from(i32::MAX - PRIORITY);
    PRIORITY + (room - since.clamp(0, room)) as i32
}

fn wait(conn: &mut Conn<'_>, ask: &Ask, claim: u64, poll: &dyn Fn() -> Option<Answer>, waiting: &dyn Fn()) -> Result<Answer> {
    let renderer = Renderer::new(ask.font.as_deref());
    let mut tick = Instant::now() + TICK;
    let mut drawn = false;
    loop {
        if let Some(answer) = poll() {
            return Ok(answer);
        }
        if Instant::now() >= tick {
            waiting();
            tick += TICK;
        }
        let msg = match conn.kept.pop_front().map(Ok).unwrap_or_else(|| conn.rx.recv_timeout(Duration::from_millis(200))) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => bail!("lost the masterhubd service"),
        };
        match msg {
            ServerMsg::Event(Event::Modules(modules)) if !can_present(&modules) => bail!("lost the keypad or dial"),
            ServerMsg::Event(Event::Claim(c)) if c.claim == claim && !drawn => {
                draw(conn, ask, &renderer, &c)?;
                drawn = true;
            }
            ServerMsg::Event(Event::Claims(list)) if drawn && !list.iter().any(|entry| entry.claim == claim) => {
                return Ok(Answer::Cancelled);
            }
            ServerMsg::Event(Event::Input(i)) if drawn && i.claim == Some(claim) && i.event == "down" => match i.control.as_str() {
                "key" => {
                    if let Some((label, _)) = ask.choices.get(i.index as usize) {
                        return Ok(Answer::Chose(label.clone()));
                    }
                }
                "dial" => return Ok(Answer::Dismissed),
                _ => {}
            },
            _ => {}
        }
    }
}

fn draw(conn: &mut Conn<'_>, ask: &Ask, renderer: &Renderer, c: &ClaimState) -> Result<()> {
    let white = Color::parse("#ffffff");
    for index in question_controls().keys {
        let face = match ask.choices.get(usize::from(index)) {
            Some((label, color)) => Face { label: Some(label.clone()), background: Some(*color), text_color: white, ..Default::default() },
            None => Face { background: Color::parse("#000000"), ..Default::default() },
        };
        let jpeg = renderer.render(&face, KEY_SIZE, None, None, c.key_turn)?;
        conn.call(Request::Frame { claim: c.claim, target: index, jpeg: DisplayImage::new("", 0, &jpeg).jpeg })?;
    }
    // A card: the asking session's name small on top, the question, a ring in the attention colour.
    let card = LiveData::Question {
        caption: ask.from.clone().unwrap_or_else(|| "Question".into()),
        text: ask.question.clone(),
        ring: ask.ring.0,
    };
    let jpeg = renderer.render(&Face::default(), DIAL_SIZE, None, Some(&card), c.dial_turn)?;
    conn.call(Request::Frame { claim: c.claim, target: TARGET_DIAL, jpeg: DisplayImage::new("", 0, &jpeg).jpeg })?;
    Ok(())
}

/// Requests on the ask's own connection. Events that arrive while waiting for an answer are
/// kept for [`wait`]: the claim's first event can come before the claim's own answer.
struct Conn<'a> {
    send: &'a mut dyn std::io::Write,
    rx: Receiver<ServerMsg>,
    kept: VecDeque<ServerMsg>,
    next: u64,
}

impl Conn<'_> {
    fn call(&mut self, request: Request) -> Result<serde_json::Value> {
        let id = self.next;
        self.next += 1;
        write_line(&mut self.send, &RequestMsg { id, request }).context("sending to masterhubd")?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left).map_err(|_| anyhow!("no answer from masterhubd"))? {
                ServerMsg::Response(Response { id: got, result, error }) if got == id => {
                    return match error {
                        Some(e) => Err(anyhow!(e)),
                        None => Ok(result.unwrap_or_default()),
                    };
                }
                other => self.kept.push_back(other),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(claim: u64, control: &str, index: u8, event: &str) -> Event {
        Event::Input(masterhub_core::ipc::InputMsg {
            serial: String::new(), control: control.into(), index, event: event.into(), value: None, claim: Some(claim),
        })
    }

    fn simulate(events: Vec<Event>) -> Result<Answer> {
        let ask = Ask::new("Continue?".into(), vec![("Yes".into(), None), ("No".into(), None)], None).unwrap();
        let state: ClaimState = serde_json::from_value(serde_json::json!({
            "claim": 7, "name": "Agent question", "active": true, "owns": question_controls(), "key_turn": 0, "dial_turn": 0
        })).unwrap();
        assert_eq!(state.owns.keys, [0, 1, 2, 3, 4]);
        assert!(state.owns.dial);
        let (sender, rx) = channel();
        sender.send(ServerMsg::Event(Event::Claims(vec![]))).unwrap();
        sender.send(ServerMsg::Event(Event::Claim(state))).unwrap();
        for event in events {
            sender.send(ServerMsg::Event(event)).unwrap();
        }
        for id in 1..=6 {
            sender.send(ServerMsg::Response(Response { id, result: None, error: None })).unwrap();
        }
        drop(sender);
        let mut frames = Vec::new();
        let mut conn = Conn { send: &mut frames, rx, kept: VecDeque::new(), next: 1 };
        let answer = wait(&mut conn, &ask, 7, &|| None, &|| {});
        let displays: Vec<_> = frames.lines().map(|line| {
            let message: RequestMsg = serde_json::from_str(&line.unwrap()).unwrap();
            let Request::Frame { claim: 7, target, jpeg } = message.request else { panic!("expected a question frame") };
            (target, jpeg)
        }).collect();
        assert_eq!(displays.iter().map(|frame| frame.0).collect::<Vec<_>>(), [0, 1, 2, 3, 4, TARGET_DIAL]);
        assert_ne!(displays[1].1, displays[2].1);
        assert_eq!(displays[2].1, displays[4].1);
        answer
    }

    #[test]
    fn losing_either_display_ends_the_hardware_wait() {
        let module = |kind| serde_json::from_value::<ModuleState>(serde_json::json!({
            "kind":kind, "serial":kind
        })).unwrap();
        let mut modules = vec![module("dial"), module("keypad")];
        assert!(can_present(&modules));
        modules[1].needs_replug = true;
        assert!(!can_present(&modules));
        for kind in ["dial", "keypad"] {
            let lost = simulate(vec![Event::Modules(vec![module(kind)]), input(7, "key", 0, "down")]);
            assert!(lost.unwrap_err().to_string().contains("lost the keypad or dial"));
        }
    }

    #[test]
    fn only_a_press_on_an_offered_choice_answers() {
        let answer = simulate(vec![
            input(8, "key", 0, "down"),
            input(7, "key", 0, "up"),
            input(7, "key", 4, "down"),
            input(7, "dial", 0, "cw"),
            input(7, "key", 1, "down"),
            input(7, "key", 0, "down"),
        ]);
        assert_eq!(answer.unwrap(), Answer::Chose("No".into()));
    }

    #[test]
    fn dial_dismisses_but_external_release_cancels() {
        assert_eq!(simulate(vec![input(7, "dial", 0, "down")]).unwrap(), Answer::Dismissed);
        assert_eq!(simulate(vec![Event::Claims(vec![])]).unwrap(), Answer::Cancelled);
    }

    #[test]
    fn same_tick_questions_use_arrival_order_without_changing_other_claims() {
        let priority = priority_at(17_970_000_000);
        let queued = |id| claim_priority(QUESTION_NAME, Some(QUESTION_PROGRAM), priority, id);
        assert!(queued(1) > queued(2));
        assert_eq!(queued(u64::MAX), PRIORITY);
        assert_eq!(claim_priority(QUESTION_NAME, None, priority, 1), priority);
        assert_eq!(claim_priority("Other", Some(QUESTION_PROGRAM), priority, 1), priority);
    }

    #[test]
    fn questions_rank_above_claims_and_older_ones_first() {
        let now = 17_970_000_000;
        assert!(priority_at(now - 1) > priority_at(now), "a tenth of a second apart");
        assert!(priority_at(now) > PRIORITY);
        assert_eq!(priority_at(0), i32::MAX);
        assert_eq!(priority_at(u64::MAX), PRIORITY);
    }
}
