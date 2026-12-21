//! Waiting prompts on the keypad: a permission prompt or a question of a hox-commander session
//! takes the top row of keys and the dial, the same way the MCP `ask` tool does, until it is
//! answered here or anywhere else. Allow, Deny (or the question's options) and Open sit on the
//! keys; pressing the dial puts the prompt away until a `hoxc` `review` action.

use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use masterhub_core::config::Color;

use super::model::{Hub, Pending, Session};
use super::{Call, shared};
use crate::mcp::ask::{self, Answer, Ask, HOXC_PROGRAM, MAX_CHOICES, MAX_QUESTION};

const POLL: Duration = Duration::from_millis(300);
/// After a failure (no keypad or dial, no service), before trying again.
const RETRY: Duration = Duration::from_secs(15);

const ALLOW: &str = "Allow";
const DENY: &str = "Deny";
const OPEN: &str = "Open";

/// One prompt on the keypad.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Prompt {
    pub session: String,
    pub title: String,
    pub request: String,
    pub tool: String,
    pub text: String,
    /// The question and its options, for a question the keys can answer.
    pub question: Option<(String, Vec<String>)>,
}

impl Prompt {
    fn of(s: &Session, p: &Pending) -> Self {
        Self { session: s.id.clone(), title: s.title.clone(), request: p.request_id.clone(), tool: p.tool.clone(), text: p.summary.clone(), question: p.question.clone() }
    }

    /// The keys, left to right: Allow, Deny and Open for a permission; the options and Open (when
    /// it fits) for a question; Open alone for one the keys cannot answer.
    pub fn choices(&self) -> Vec<(String, Option<Color>)> {
        let color = |c: &str| Color::parse(c);
        match &self.question {
            None if self.tool == "AskUserQuestion" => vec![(OPEN.into(), color("#1f6feb"))],
            None => vec![(ALLOW.into(), color("#2da44e")), (DENY.into(), color("#cf222e")), (OPEN.into(), color("#1f6feb"))],
            Some((_, options)) => {
                let mut seen = HashSet::new();
                let mut v: Vec<(String, Option<Color>)> = options
                    .iter()
                    .map(|o| o.trim().to_owned())
                    .filter(|o| !o.is_empty() && seen.insert(o.clone()))
                    .take(MAX_CHOICES)
                    .map(|o| (o, None))
                    .collect();
                if v.len() < MAX_CHOICES && !seen.contains(OPEN) {
                    v.push((OPEN.into(), color("#1f6feb")));
                }
                v
            }
        }
    }

    /// What a chosen key does: a call to the hub, or `None` to open the session.
    pub fn answer(&self, label: &str) -> Option<Call> {
        let decide = |allow, answer| Call::Decide { session: self.session.clone(), request: self.request.clone(), allow, answer };
        match (&self.question, label) {
            (Some((q, options)), l) if options.iter().any(|o| o.trim() == l) => Some(decide(true, Some((q.clone(), l.to_owned())))),
            (_, OPEN) => None,
            (None, ALLOW) => Some(decide(true, None)),
            (None, DENY) => Some(decide(false, None)),
            _ => None,
        }
    }
}

/// The oldest prompt of the most urgent session that is not put away.
pub(super) fn next(hub: &Hub, snoozed: &HashSet<String>, answered: &HashSet<String>) -> Option<Prompt> {
    let mut sessions: Vec<&Session> = hub.sessions.values().filter(|s| !s.waiting_prompts().is_empty() && hub.machine_online(s)).collect();
    // The longest waiting first.
    sessions.sort_by_key(|s| (s.updated_at, s.id.clone()));
    sessions.into_iter().find_map(|s| {
        s.waiting_prompts().iter().find(|p| !snoozed.contains(&p.request_id) && !answered.contains(&p.request_id)).map(|p| Prompt::of(s, p))
    })
}

fn still_pending(hub: &Hub, prompt: &Prompt) -> bool {
    hub.sessions.get(&prompt.session).is_some_and(|s| s.waiting_prompts().iter().any(|p| p.request_id == prompt.request))
}

/// The popup thread.
pub(super) fn run() {
    // Answered here but not yet resolved by the hub: not shown again meanwhile.
    let mut answered: HashSet<String> = HashSet::new();
    let mut retry_at = Instant::now();
    let mut failing = false;
    loop {
        thread::sleep(POLL);
        let found = shared(|s| {
            let pending: HashSet<String> = s.hub.sessions.values().flat_map(|x| x.waiting_prompts().iter().map(|p| p.request_id.clone())).collect();
            answered.retain(|r| pending.contains(r));
            s.snoozed.retain(|r| pending.contains(r));
            let on = s.connected && s.settings.popup() && s.used;
            on.then(|| next(&s.hub, &s.snoozed, &answered).map(|p| (p, s.style.clone()))).flatten()
        })
        .flatten();
        let Some((prompt, style)) = found else { continue };
        if Instant::now() < retry_at {
            continue;
        }
        let question: String = prompt.text.chars().take(MAX_QUESTION).collect();
        let mut a = match Ask::new(question, prompt.choices(), style.font.clone()) {
            Ok(a) => a,
            Err(e) => {
                log::warn!("hoxc prompt {}: {e:#}", prompt.request);
                super::snooze(&prompt.request);
                continue;
            }
        };
        a.from = Some(prompt.title.clone()).filter(|t| !t.is_empty());
        a.program = HOXC_PROGRAM;
        if let Some(c) = style.attention {
            a.ring = Color(c);
        }
        log::info!("hoxc: prompt {} of session {} on the keypad", prompt.request, prompt.session);
        let poll = || {
            let current = shared(|s| s.connected && s.settings.popup() && s.used && still_pending(&s.hub, &prompt) && !s.snoozed.contains(&prompt.request));
            (!current.unwrap_or(false)).then_some(Answer::Cancelled)
        };
        match ask::run(&a, &poll, &|| {}) {
            Ok(Answer::Chose(label)) => {
                failing = false;
                match prompt.answer(&label) {
                    Some(call) => {
                        log::info!("hoxc: {label} for prompt {}", prompt.request);
                        answered.insert(prompt.request.clone());
                        super::call(call);
                    }
                    None => {
                        super::snooze(&prompt.request);
                        super::open(&prompt.session);
                    }
                }
            }
            Ok(Answer::Dismissed) => {
                failing = false;
                log::info!("hoxc: prompt {} put away", prompt.request);
                super::snooze(&prompt.request);
            }
            Ok(_) => failing = false,
            Err(e) => {
                if !failing {
                    log::warn!("hoxc: cannot show prompts on the keypad: {e:#}");
                }
                failing = true;
                retry_at = Instant::now() + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hub() -> Hub {
        let pending = |id: &str, tool: &str, input: serde_json::Value| json!({"request_id": id, "request": {"tool_name": tool, "input": input}});
        Hub::from_state(&json!({
            "machines": [{"id": "m", "name": "desk", "online": true}],
            "sessions": [
                {"id": "new", "title": "Newer", "machine_id": "m", "lifecycle": "idle", "updated_at": 20,
                 "state": {"pending_requests": [pending("q", "AskUserQuestion", json!({"questions": [{"question": "Ship it?", "options": [{"label": "Yes"}, {"label": "No"}]}]}))]}},
                {"id": "old", "title": "Older", "machine_id": "m", "lifecycle": "running", "updated_at": 10,
                 "state": {"pending_requests": [pending("p", "Bash", json!({"command": "rm -rf target"}))]}},
                {"id": "dead", "title": "Stopped", "machine_id": "m", "lifecycle": "stopped", "updated_at": 1,
                 "state": {"pending_requests": [pending("x", "Bash", json!({}))]}},
            ],
        }))
    }

    #[test]
    fn oldest_live_prompt_first_and_put_away_ones_skipped() {
        let h = hub();
        let none = HashSet::new();
        let first = next(&h, &none, &none).unwrap();
        assert_eq!((first.session.as_str(), first.text.as_str()), ("old", "Bash: rm -rf target"));
        assert_eq!(first.choices().iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), [ALLOW, DENY, OPEN]);
        assert_eq!(first.answer(ALLOW), Some(Call::Decide { session: "old".into(), request: "p".into(), allow: true, answer: None }));
        assert_eq!(first.answer(DENY), Some(Call::Decide { session: "old".into(), request: "p".into(), allow: false, answer: None }));
        assert_eq!(first.answer(OPEN), None);
        let put_away = HashSet::from(["p".to_owned()]);
        let second = next(&h, &put_away, &none).unwrap();
        assert_eq!(second.request, "q");
        assert_eq!(second.choices().iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["Yes", "No", OPEN]);
        assert_eq!(second.answer("No"), Some(Call::Decide { session: "new".into(), request: "q".into(), allow: true, answer: Some(("Ship it?".into(), "No".into())) }));
        assert!(next(&h, &put_away, &HashSet::from(["q".to_owned()])).is_none(), "a stopped session's prompt never shows");
        assert!(still_pending(&h, &second));
    }

    #[test]
    fn questions_the_keys_cannot_answer_only_open() {
        let p = Prompt { session: "s".into(), title: String::new(), request: "r".into(), tool: "AskUserQuestion".into(), text: "Pick two".into(), question: None };
        assert_eq!(p.choices().len(), 1);
        let five = Prompt { question: Some(("?".into(), (1..=6).map(|i| i.to_string()).collect())), ..p };
        assert_eq!(five.choices().iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5"], "no room for Open");
    }
}
