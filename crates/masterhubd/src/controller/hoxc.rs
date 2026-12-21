//! hox-commander sessions on keys and the dial (see [`crate::hoxc`]): which session each
//! `hoxc_session` slot shows, paging, presses, `hoxc` actions and the Base status light.
//!
//! A session key's image carries a binding (`hoxc`, session id, the prompt it shows), so an
//! action on that key acts on what was on screen when it was pressed, never on a session that
//! moved into its place, and only once the image has been on the key for a moment.

use super::*;
use crate::hoxc::model::{Badge, Filter, Hub, Session};
use crate::hoxc::{self, Call};
use masterhub_core::config::{HoxcAction, HoxcVerb, StatusLeds};

/// Grey for stopped, offline and observed sessions.
const IDLE: Rgb = Rgb::new(0x6e, 0x6e, 0x78);
const ERROR: Rgb = Rgb::new(0xeb, 0x46, 0x3c);
/// A press within this long of the key's image changing is ignored.
const SETTLE: Duration = Duration::from_millis(180);

fn filter_of(w: &Widget) -> Option<(Filter, u8)> {
    let Widget::HoxcSession { slot, view, machine, project, agent } = w else { return None };
    Some((Filter { view: *view, machine: machine.clone(), project: project.clone(), agent: agent.clone() }, *slot))
}

/// The binding of a session key: session id and the prompt shown (empty for none).
fn binding(session: &str, request: &str) -> String {
    format!("hoxc\n{session}\n{request}")
}

fn parse_binding(id: &str) -> Option<(String, String)> {
    let mut parts = id.strip_prefix("hoxc\n")?.splitn(2, '\n');
    Some((parts.next()?.to_owned(), parts.next().unwrap_or_default().to_owned()))
}

/// What a session looks like on a key or the dial.
pub(super) fn card(hub: &Hub, s: &Session, colors: &StatusLeds, blink_on: bool, above: Option<Rgb>, below: Option<Rgb>) -> LiveData {
    let online = hub.machine_online(s);
    let badge = s.badge(online);
    let (color, faded) = match badge {
        Badge::Permission | Badge::Question | Badge::Limited => (colors.attention.0, false),
        Badge::Thinking | Badge::Starting | Badge::Waking => (colors.working.0, false),
        Badge::YourTurn => (colors.ready.0, !s.unread()),
        Badge::Error => (ERROR, false),
        _ => (IDLE, true),
    };
    let machine = hub.machine_name(&s.machine_id);
    let sub = if s.agent == "claude" { machine } else { format!("{machine} · {}", s.agent) };
    let doing = s.waiting_prompts().first().map(|p| p.summary.clone()).or_else(|| s.last_message.clone());
    LiveData::Agent {
        name: if s.title.is_empty() { "Untitled".into() } else { s.title.clone() },
        badge: badge.label().into(),
        sub,
        color,
        flash: s.needs_you() && !blink_on,
        faded,
        unread: s.unread() && s.live(),
        above,
        below,
        doing,
        progress: s.context,
    }
}

impl Controller {
    /// How many slots of `filter` are on screen: one past the highest.
    fn hoxc_slots(&self, filter: &Filter) -> usize {
        let slots = self.visible_widgets().into_iter().filter_map(|w| filter_of(&w).filter(|(f, _)| f == filter).map(|(_, slot)| usize::from(slot) + 1));
        slots.max().unwrap_or(1)
    }

    /// What a `hoxc_session` widget shows now, with its binding; `None` for an empty slot.
    fn hoxc_session_live(&self, w: &Widget) -> Option<(LiveData, String)> {
        let (filter, slot) = filter_of(w)?;
        let slots = self.hoxc_slots(&filter);
        let offset = self.hoxc_offsets.get(&filter).copied().unwrap_or(0);
        let colors = &self.config.status;
        hoxc::with(|hub, style| {
            let rows = hub.list(&filter, style.sort);
            let start = offset.min(rows.len().saturating_sub(1));
            let s = rows.get(start + usize::from(slot))?;
            let arrow = |off: &[&Session]| {
                (!off.is_empty()).then(|| if off.iter().any(|s| s.needs_you()) { colors.attention.0 } else { Rgb::new(0xff, 0xff, 0xff) })
            };
            let above = if slot == 0 { arrow(&rows[..start]) } else { None };
            let last = usize::from(slot) + 1 == slots;
            let below = if last { arrow(&rows[(start + slots).min(rows.len())..]) } else { None };
            let request = s.waiting_prompts().first().map_or("", |p| p.request_id.as_str());
            Some((card(hub, s, colors, self.blink_on, above, below), binding(&s.id, request)))
        })
        .flatten()
    }

    /// Refresh what `w` shows, if it is a hoxc widget.
    pub(super) fn set_hoxc_live(&mut self, w: &Widget) {
        match w {
            Widget::HoxcSession { .. } => match self.hoxc_session_live(w) {
                Some((live, bound)) => {
                    self.live.insert(w.clone(), live);
                    self.hoxc_bound.insert(w.clone(), bound);
                }
                None => {
                    self.live.remove(w);
                    self.hoxc_bound.remove(w);
                }
            },
            Widget::HoxcUsage { .. } | Widget::HoxcMachine { .. } => {
                if let Some(live) = hoxc::live(w) {
                    self.live.insert(w.clone(), live);
                }
            }
            _ => {}
        }
    }

    /// Redraw every hoxc widget on screen.
    pub(super) fn refresh_hoxc(&mut self) {
        let widgets: Vec<Widget> = self.visible_widgets().into_iter().filter(Widget::is_hoxc).collect();
        if widgets.is_empty() {
            return;
        }
        for w in &widgets {
            self.set_hoxc_live(w);
        }
        self.hoxc_bound.retain(|w, _| widgets.contains(w));
        self.refresh_all();
    }

    /// The hub changed: the Base light and the widgets.
    pub(super) fn hoxc_changed(&mut self) {
        hoxc::seen();
        self.update_status();
        self.refresh_hoxc();
        self.publish_sessions();
    }

    /// The status of every hoxc session, for the Base light.
    pub(super) fn hoxc_statuses(&self) -> Vec<Status> {
        if !self.config.status.enabled || !self.config.hoxc.status() || !self.config.uses_hoxc() {
            return Vec::new();
        }
        hoxc::with(|hub, _| hub.statuses().collect()).unwrap_or_default()
    }

    /// The hoxc integration reports this Claude Code session itself.
    pub(super) fn reported_by_hoxc(&self, r: &Reporter) -> bool {
        r.hoxc && self.config.uses_hoxc() && hoxc::connected()
    }

    /// Settings for the hoxc threads from the config.
    pub(super) fn hoxc_style(config: &Config) -> hoxc::Style {
        hoxc::Style { font: config.font.clone(), attention: Some(config.status.attention.0), sort: config.status.sort }
    }

    /// A dial turn or a press on a `hoxc_session` control; whether this took the event. An unbound
    /// dial pages through the sessions, and a key or dial with no actions opens its session.
    pub(super) fn hoxc_input(&mut self, serial: &str, control: &str, index: u8, event: &str, at: Instant) -> bool {
        let target = match control {
            "key" => self.key_of(serial, index),
            "dial" if self.picker.is_none() => TARGET_DIAL,
            _ => return false,
        };
        let Some(widget) = self.face_for(serial, target).and_then(|f| f.widget).map(|w| w.widget) else { return false };
        let Some((filter, _)) = filter_of(&widget) else { return false };
        if matches!(event, "cw" | "ccw") {
            if control != "dial" || self.dial_for(serial).is_some_and(|d| d.cw.is_some() || d.ccw.is_some()) {
                return false;
            }
            self.hoxc_scroll(&filter, if event == "cw" { 1 } else { -1 });
            return true;
        }
        let unbound = match control {
            "key" => self.key_ref(serial, index).is_some_and(|k| k.press.is_none() && k.release.is_none() && k.long_press.is_none()),
            _ => self.dial_for(serial).is_some_and(|d| d.press.is_none() && d.release.is_none() && d.long_press.is_none()),
        };
        if !unbound {
            return false;
        }
        if event == "down" {
            self.hoxc_origin = Some((serial.to_owned(), target, at));
            self.hoxc_action(&HoxcAction::new(HoxcVerb::Open));
        }
        true
    }

    /// Move the slots of `filter` by `by` sessions.
    fn hoxc_scroll(&mut self, filter: &Filter, by: isize) {
        let len = hoxc::with(|hub, style| hub.list(filter, style.sort).len()).unwrap_or(0);
        let offset = self.hoxc_offsets.entry(filter.clone()).or_default();
        let to = offset.saturating_add_signed(by).min(len.saturating_sub(1));
        if to != *offset {
            *offset = to;
            self.refresh_hoxc();
        }
    }

    /// Page every visible session list by its number of slots.
    fn hoxc_page(&mut self, forward: bool) {
        let mut filters: Vec<Filter> = self.visible_widgets().iter().filter_map(filter_of).map(|(f, _)| f).collect();
        filters.dedup();
        for f in filters {
            let step = self.hoxc_slots(&f) as isize;
            self.hoxc_scroll(&f, if forward { step } else { -step });
        }
    }

    /// The session (and the prompt shown with it) that an action bound to the pressed control
    /// is about: what its image showed. `Err` when the press came while the image was changing.
    fn hoxc_pressed(&self) -> Result<Option<(String, String)>, ()> {
        let Some((serial, target, at)) = &self.hoxc_origin else { return Ok(None) };
        let Some((id, written)) = self.modules.get(serial).and_then(|m| m.bindings.get(target)) else { return Ok(None) };
        let Some(bound) = parse_binding(id) else { return Ok(None) };
        match written.get() {
            Some(time) if at.saturating_duration_since(*time) >= SETTLE => Ok(Some(bound)),
            _ => Err(()),
        }
    }

    /// Run a `hoxc` action.
    pub(super) fn hoxc_action(&mut self, a: &HoxcAction) {
        let pressed = self.hoxc_pressed();
        self.hoxc_origin = None;
        match a.verb {
            HoxcVerb::Next | HoxcVerb::Prev => return self.hoxc_page(a.verb == HoxcVerb::Next),
            HoxcVerb::Review => return hoxc::review(),
            _ => {}
        }
        if !hoxc::connected() {
            return log::warn!("hoxc {:?}: not connected to the hub", a.verb);
        }
        match a.verb {
            HoxcVerb::Wake => {
                let want = a.machine.as_deref().unwrap_or_default();
                match hoxc::with(|hub, _| hub.find_machine(want).map(|m| m.id.clone())).flatten() {
                    Some(id) => hoxc::call(Call::Wake(id)),
                    None => log::warn!("hoxc wake: no machine {want:?}"),
                }
                return;
            }
            HoxcVerb::New => {
                let project = a.project.as_deref().unwrap_or_default();
                let found = hoxc::with(|hub, _| {
                    let p = hub.find_project(project)?.id.clone();
                    let m = match a.machine.as_deref() {
                        Some(m) => Some(hub.find_machine(m)?.id.clone()),
                        None => None,
                    };
                    Some((p, m))
                })
                .flatten();
                match found {
                    Some((project, machine)) => hoxc::call(Call::New { project, machine, agent: a.agent.clone(), model: a.model.clone(), text: a.text.clone() }),
                    None => log::warn!("hoxc new: no project {project:?} (or no such machine)"),
                }
                return;
            }
            _ => {}
        }
        // The session: named, the first that needs you, or the one on the pressed control.
        let target = match (a.session.as_deref(), pressed) {
            (Some("attention"), _) | (None, Ok(None)) => {
                hoxc::with(|hub, _| hub.first_attention().map(|s| (s.id.clone(), first_prompt(s)))).flatten()
            }
            (Some(id), _) => hoxc::with(|hub, _| hub.sessions.get(id).map(|s| (s.id.clone(), first_prompt(s)))).flatten(),
            (None, Ok(Some(bound))) => Some(bound),
            (None, Err(())) => return log::info!("hoxc {:?}: pressed while the key was changing, ignored", a.verb),
        };
        let Some((session, request)) = target else { return log::info!("hoxc {:?}: no session", a.verb) };
        let s = session.clone();
        let call = match a.verb {
            HoxcVerb::Open => return hoxc::open(&session),
            HoxcVerb::Read => match hoxc::with(|hub, _| hub.sessions.get(&s).map(|x| x.seq)).flatten() {
                Some(seq) => Call::Read { session, seq },
                None => return,
            },
            HoxcVerb::Interrupt => Call::Interrupt(session),
            HoxcVerb::Stop => Call::Stop(session),
            HoxcVerb::Resume => Call::Resume(session),
            HoxcVerb::Archive => Call::Archive(session),
            HoxcVerb::Allow | HoxcVerb::Deny => {
                // Only a prompt that is still waiting, and never answer a question blindly.
                let live = hoxc::with(|hub, _| {
                    hub.sessions.get(&s).and_then(|x| x.waiting_prompts().iter().find(|p| p.request_id == request).map(|p| p.tool.clone()))
                })
                .flatten();
                match live {
                    None => return log::info!("hoxc {:?}: the prompt on that key is no longer waiting", a.verb),
                    Some(tool) if tool == "AskUserQuestion" && a.verb == HoxcVerb::Allow => {
                        return log::info!("hoxc allow: a question needs an answer, not allow; use the popup or open the session");
                    }
                    Some(_) => Call::Decide { session, request, allow: a.verb == HoxcVerb::Allow, answer: None },
                }
            }
            HoxcVerb::Send => Call::Send { session, text: a.text.clone().unwrap_or_default() },
            HoxcVerb::Switch => {
                let to = hoxc::with(|hub, _| hub.sessions.get(&s).and_then(|x| hoxc::switch_target(hub, &x.account_id))).flatten();
                match to {
                    Some(account) => Call::Limit { session, account: Some(account) },
                    None => return log::info!("hoxc switch: no other account to switch to"),
                }
            }
            HoxcVerb::Wait => Call::Limit { session, account: None },
            HoxcVerb::Next | HoxcVerb::Prev | HoxcVerb::Review | HoxcVerb::Wake | HoxcVerb::New => return,
        };
        hoxc::call(call);
    }
}

fn first_prompt(s: &Session) -> String {
    s.waiting_prompts().first().map(|p| p.request_id.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::tests::controller;
    use super::*;
    use crate::hid::ModuleInfo;
    use masterhub_proto::{InputReport, KEY_COUNT, ModuleKind};
    use std::sync::mpsc::{Receiver, channel};

    const CONFIG: &str = r#"
[hoxc]
popup = false
[[profile]]
name = "Test"
[[profile.page]]
name = "Main"
[[profile.page.key]]
index = 0
widget = { kind = "hoxc_session" }
press = { hoxc = { do = "deny" } }
[[profile.page.key]]
index = 1
widget = { kind = "hoxc_session", slot = 1 }
"#;

    fn connect(c: &mut Controller) -> Receiver<DeviceCmd> {
        let info = ModuleInfo { kind: ModuleKind::Keypad, serial: "keys".into(), path: String::new(), usb_bus: None, usb_ports: None };
        let (commands, rx) = channel();
        c.handle(Msg::Connected { info, firmware: None, commands, needs_replug: false });
        rx
    }

    fn written(rx: &Receiver<DeviceCmd>, at: Instant) {
        for cmd in rx.try_iter() {
            if let DeviceCmd::Image { written: Some(done), .. } = cmd {
                let _ = done.set(at);
            }
        }
    }

    #[test]
    fn keys_act_on_the_session_and_prompt_they_showed() {
        crate::hoxc::install_for_test(Hub::from_state(&serde_json::json!({
            "machines": [{"id": "m", "name": "desk", "online": true}],
            "sessions": [
                {"id": "a", "title": "Fix it", "machine_id": "m", "lifecycle": "idle", "updated_at": 5,
                 "state": {"pending_requests": [{"request_id": "r", "request": {"tool_name": "Bash", "input": {"command": "ls"}}}]}},
                {"id": "b", "title": "Docs", "machine_id": "m", "lifecycle": "running", "updated_at": 9},
            ],
        })));
        let calls = || std::mem::take(&mut *crate::hoxc::CALLS.lock().unwrap());
        calls();
        let mut c = controller(CONFIG);
        let keys = connect(&mut c);
        c.handle(Msg::HoxcChanged);
        assert_eq!(c.shown_status, Some(Status::Attention));
        assert_eq!(c.modules["keys"].bindings[&c.key_of("keys", 0)].0, binding("a", "r"));
        assert_eq!(c.modules["keys"].bindings[&c.key_of("keys", 1)].0, binding("b", ""));
        let press = |c: &mut Controller, key: usize, at| {
            c.input("keys", InputReport::Keys(std::array::from_fn(|i| i == key)), at);
            c.input("keys", InputReport::Keys([false; KEY_COUNT]), at);
        };
        let start = Instant::now();
        press(&mut c, 0, start);
        assert!(calls().is_empty(), "not on the key yet");
        written(&keys, start);
        press(&mut c, 0, start + Duration::from_millis(50));
        assert!(calls().is_empty(), "too soon after the image changed");
        press(&mut c, 0, start + Duration::from_secs(1));
        assert_eq!(calls(), [Ok(Call::Decide { session: "a".into(), request: "r".into(), allow: false, answer: None })]);
        press(&mut c, 1, start + Duration::from_secs(1));
        assert_eq!(calls(), [Err("b".into())], "a key without actions opens its session");
        c.handle(Msg::RunAction { action: Action::Hoxc(HoxcAction::new(HoxcVerb::Allow)), value: None });
        assert_eq!(calls(), [Ok(Call::Decide { session: "a".into(), request: "r".into(), allow: true, answer: None })], "else the first that needs you");
    }

    #[test]
    fn bindings_round_trip() {
        assert_eq!(parse_binding(&binding("s1", "r1")), Some(("s1".into(), "r1".into())));
        assert_eq!(parse_binding(&binding("s1", "")), Some(("s1".into(), String::new())));
        assert_eq!(parse_binding("question/7"), None);
    }

    #[test]
    fn cards_take_the_state_colours() {
        let colors = StatusLeds::default();
        let hub = Hub::from_state(&serde_json::json!({
            "machines": [{"id": "m", "name": "desk", "online": true}],
            "sessions": [
                {"id": "a", "title": "Fix it", "machine_id": "m", "lifecycle": "idle", "agent": "codex", "seq": 2, "read_seq": 1,
                 "state": {"pending_requests": [{"request_id": "r", "request": {"tool_name": "Bash", "input": {"command": "ls"}}}],
                           "context_usage": {"percentage": 25}}},
                {"id": "b", "title": "", "machine_id": "m", "lifecycle": "stopped"},
            ],
        }));
        let LiveData::Agent { name, badge, sub, color, flash, doing, progress, unread, .. } = card(&hub, &hub.sessions["a"], &colors, false, None, None) else {
            panic!()
        };
        assert_eq!((name.as_str(), badge.as_str(), sub.as_str()), ("Fix it", "Permission", "desk · codex"));
        assert_eq!((color, flash, unread), (colors.attention.0, true, true));
        assert_eq!((doing.as_deref(), progress), (Some("Bash: ls"), Some(0.25)));
        let LiveData::Agent { name, badge, color, faded, .. } = card(&hub, &hub.sessions["b"], &colors, true, None, None) else { panic!() };
        assert_eq!((name.as_str(), badge.as_str(), color, faded), ("Untitled", "Stopped", IDLE, true));
    }

    /// Render the keypad and dial from the real hub's state into `PREVIEW_DIR` (read-only):
    /// `PREVIEW_DIR=/tmp/x cargo test -p masterhubd hoxc_live_render -- --ignored`.
    #[test]
    #[ignore = "needs a hox-commander hub on the tailnet"]
    fn hoxc_live_render() {
        let dir = std::env::var("PREVIEW_DIR").expect("PREVIEW_DIR");
        crate::hoxc::install_for_test(crate::hoxc::live_hub());
        let mut toml = String::from("[hoxc]\npopup = false\n[[profile]]\nname = \"T\"\n[[profile.page]]\nname = \"P\"\n");
        for i in 0..10 {
            toml += &format!("[[profile.page.key]]\nindex = {i}\nwidget = {{ kind = \"hoxc_session\", slot = {i} }}\n");
        }
        toml += "[[profile.page.key]]\nindex = 13\nwidget = { kind = \"hoxc_usage\" }\n[[profile.page.key]]\nindex = 14\nwidget = { kind = \"hoxc_usage\", bucket = \"seven_day\" }\n";
        toml += "[profile.dial]\nwidget = { kind = \"hoxc_session\", view = \"recent\" }\n";
        let mut c = controller(&toml);
        let keys = connect(&mut c);
        let info = ModuleInfo { kind: ModuleKind::Dial, serial: "dial".into(), path: String::new(), usb_bus: None, usb_ports: None };
        let (commands, dial) = channel();
        c.handle(Msg::Connected { info, firmware: None, commands, needs_replug: false });
        c.handle(Msg::HoxcChanged);
        c.sample_widgets();
        c.refresh_all();
        let mut n = 0;
        for (name, rx) in [("key", &keys), ("dial", &dial)] {
            for cmd in rx.try_iter() {
                if let DeviceCmd::Image { target, jpeg, .. } = cmd {
                    std::fs::write(format!("{dir}/{name}-{target:?}.jpg"), jpeg.as_slice()).unwrap();
                    n += 1;
                }
            }
        }
        println!("{n} images, status {:?}", c.shown_status);
    }
}
