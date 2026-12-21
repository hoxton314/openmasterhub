//! Session sources share the controller's normal face, claim and input paths.
use super::*;
use masterhub_core::config::{SessionView, StatusLeds};
use masterhub_sessions::{Activation, Binding, Connection, Registry, Row, State as Phase};
use std::sync::mpsc::SyncSender;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Filter {
    provider: Option<String>,
    instance: Option<String>,
    project_id: Option<String>,
    view: SessionView,
}

impl Filter {
    fn rows<'a>(&self, registry: &'a Registry) -> Vec<Row<'a>> {
        let mut rows: Vec<_> = registry
            .rows()
            .filter(|r| {
                self.provider.as_deref().is_none_or(|p| p == r.provider)
                    && self.instance.as_deref().is_none_or(|i| i == r.instance)
                    && self.project_id.as_deref().is_none_or(|p| Some(p) == r.project_id)
                    && match self.view {
                        SessionView::All => true,
                        SessionView::Recent => r.visited.is_some(),
                        SessionView::Attention => r.session.state == Phase::Waiting,
                    }
            })
            .collect();
        if self.view == SessionView::Recent {
            rows.sort_by_key(|r| Reverse(r.visited));
        }
        rows
    }
}

#[derive(Default)]
pub(super) struct Sources {
    pub(super) registry: Registry,
    pub(super) events: BTreeMap<Connection, SyncSender<Activation>>,
    pub(super) offsets: HashMap<Filter, usize>,
}

impl Sources {
    pub(super) fn card(&self, widget: &Widget, colors: &StatusLeds) -> Option<(LiveData, Option<Binding>)> {
        let Widget::AgentSession { provider, instance, project_id, view, slot, navigate } = widget else { return None };
        let filter = Filter { provider: provider.clone(), instance: instance.clone(), project_id: project_id.clone(), view: *view };
        let rows = filter.rows(&self.registry);
        let start = self.offsets.get(&filter).copied().unwrap_or(0).min(rows.len().saturating_sub(1));
        let row = rows.get(start + usize::from(*slot))?;
        let ring = match row.session.state {
            Phase::Waiting | Phase::Failed => colors.attention.0,
            Phase::Running | Phase::Blocked => colors.working.0,
            Phase::Idle | Phase::Completed => colors.ready.0,
        };
        let card = LiveData::Card {
            caption: row.label.into(),
            name: match row.depth {
                0 => row.session.title.clone(),
                1 => format!("› {}", row.session.title),
                n => format!("›{n} {}", row.session.title),
            },
            sub: row.activity.map(str::to_owned).unwrap_or_else(|| format!("{:?}", row.session.state)),
            ring,
        };
        Some((card, navigate.then(|| row.binding.clone())))
    }
}

impl Controller {
    pub(super) fn refresh_sources(&mut self) {
        self.update_status();
        self.sources.offsets.retain(|filter, offset| {
            *offset = (*offset).min(filter.rows(&self.sources.registry).len().saturating_sub(1));
            *offset > 0
        });
        if self.visible_widgets().iter().any(|w| matches!(w, Widget::AgentSession { .. })) {
            self.refresh_all();
        }
    }

    pub(super) fn source_input(&mut self, serial: &str, control: &str, index: u8, event: &str, at: Instant) -> bool {
        let target = match control {
            "key" => self.key_of(serial, index),
            "dial" if self.picker.is_none() => TARGET_DIAL,
            _ => return false,
        };
        let Some(Widget::AgentSession { provider, instance, project_id, view, navigate, .. }) =
            self.face_for(serial, target).and_then(|f| f.widget).map(|w| w.widget)
        else {
            return false;
        };
        if matches!(event, "cw" | "ccw") {
            if self.dial_for(serial).is_some_and(|d| d.cw.is_some() || d.ccw.is_some()) {
                return false;
            }
            let filter = Filter { provider, instance, project_id, view };
            let len = filter.rows(&self.sources.registry).len();
            let offset = self.sources.offsets.entry(filter).or_default();
            *offset = if event == "cw" { (*offset + 1).min(len.saturating_sub(1)) } else { offset.saturating_sub(1) };
            self.refresh_sources();
            return true;
        }
        if navigate
            && event == "down"
            && let Some(display) = self.modules.get(serial).and_then(|m| m.source_displays.get(&target))
            && let Some((owner, activation)) = self.sources.registry.press(display, at)
            && let Some(events) = self.sources.events.get(&owner)
        {
            let _ = events.try_send(activation);
        }
        navigate
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::controller;
    use super::*;
    use masterhub_sessions::{Accepted, Method};
    use std::sync::mpsc::{channel, sync_channel};

    const CONFIG: &str = r#"
[status]
source_attention = true
[[profile]]
name = "Test"
[[profile.page]]
name = "Sessions"
[[profile.page.key]]
index = 0
widget = { kind = "agent_session", provider = "opencode", view = "attention", navigate = true }
[profile.dial]
widget = { kind = "agent_session", provider = "opencode", navigate = true }
"#;

    fn connect(c: &mut Controller, serial: &str, kind: ModuleKind) -> Receiver<DeviceCmd> {
        let info = ModuleInfo { kind, serial: serial.into(), path: String::new(), usb_bus: None, usb_ports: None };
        let (commands, rx) = channel();
        c.handle(Msg::Connected { info, firmware: None, commands, needs_replug: false });
        rx
    }

    fn publish(c: &mut Controller, instance: &str, owner: Connection) -> Receiver<Activation> {
        let (events, rx) = sync_channel(2);
        let mut lease = 0;
        for line in include_str!("../../../masterhub-sessions/tests/fixtures/opencode.jsonl").lines() {
            let mut msg: masterhub_sessions::Request = serde_json::from_str(line).unwrap();
            match &mut msg.method {
                Method::RegisterSessionSource { instance: name, .. } => *name = instance.into(),
                Method::ReplaceSessions { lease: current, .. } | Method::ReplaceSessionTree { lease: current, .. } => *current = lease,
            }
            let (reply, result) = sync_channel(1);
            c.handle(Msg::Source { owner, method: msg.method, events: events.clone(), reply });
            if let Accepted::Registered { lease: id, .. } = result.recv().unwrap().unwrap() {
                lease = id;
            }
        }
        rx
    }

    fn complete(rx: &Receiver<DeviceCmd>, at: Instant) {
        let done = rx
            .try_iter()
            .filter_map(|cmd| match cmd {
                DeviceCmd::Image { written, .. } => written,
                _ => None,
            })
            .last()
            .unwrap();
        done.set(at).unwrap();
    }

    #[test]
    fn a_question_and_a_session_never_share_a_completed_write() {
        let mut c = controller(CONFIG);
        let keys = connect(&mut c, "keys", ModuleKind::Keypad);
        let dial = connect(&mut c, "dial", ModuleKind::Dial);
        let events = publish(&mut c, "one", Connection(1));
        let pixels = c.modules["keys"].shown[&0].clone();
        let start = Instant::now();
        let ready = start + Duration::from_secs(1);
        complete(&keys, start);
        c.handle(Msg::Claim {
            claim: 17, name: "Agent question".into(), controls: Controls { keys: vec![0], dial: true, ..Default::default() },
            apps: vec![], priority: 100, pid: None, program: Some("OpenMasterHUB MCP".into()),
        });
        c.handle(Msg::Frame { claim: 17, target: TARGET_DIAL, jpeg: pixels.clone() });
        complete(&dial, start);
        c.handle(Msg::Frame { claim: 17, target: 0, jpeg: pixels });
        let id = c.question_binding(17).unwrap();
        assert!(!c.binding_ready("keys", 0, &id, ready));
        complete(&keys, start);
        assert!(c.binding_ready("keys", 0, &id, ready));
        c.handle(Msg::Release { claim: 17 });
        assert!(!c.binding_ready("keys", 0, &id, ready));
        let press = |c: &mut Controller| {
            c.input("keys", InputReport::Keys(std::array::from_fn(|i| i == 0)), ready);
            c.input("keys", InputReport::Keys([false; KEY_COUNT]), ready);
        };
        press(&mut c);
        assert!(events.try_recv().is_err());
        complete(&keys, start);
        press(&mut c);
        assert_eq!(events.try_recv().unwrap().session_id, "s1");
    }

    #[test]
    fn only_the_visible_owner_receives_navigation_after_a_complete_write() {
        let mut c = controller(CONFIG);
        let keys = connect(&mut c, "keys", ModuleKind::Keypad);
        let first = publish(&mut c, "one", Connection(1));
        let second = publish(&mut c, "two", Connection(2));
        assert_eq!(c.shown_status, Some(Status::Attention));
        let start = Instant::now();
        let ready = start + Duration::from_millis(180);
        let press = |c: &mut Controller, at| {
            c.input("keys", InputReport::Keys(std::array::from_fn(|i| i == 0)), at);
            c.input("keys", InputReport::Keys([false; KEY_COUNT]), at);
        };
        press(&mut c, ready);
        complete(&keys, start);
        press(&mut c, start);
        assert!(first.try_recv().is_err());
        press(&mut c, ready);
        assert_eq!(first.try_recv().unwrap().session_id, "s1");
        c.handle(Msg::SourceGone(Connection(1)));
        // The replacement has exactly the same pixels, but needs a new write.
        press(&mut c, ready);
        assert!(second.try_recv().is_err());
        complete(&keys, start);
        press(&mut c, ready);
        assert_eq!(second.try_recv().unwrap().session_id, "s1");
        c.handle(Msg::SourceGone(Connection(2)));
        assert_eq!(c.shown_status, None);
        assert!(c.modules["keys"].source_displays.is_empty());
    }

    #[test]
    fn dial_browses_without_fabricating_visits_or_enabling_attention() {
        let mut c = controller(&CONFIG.replace("source_attention = true", ""));
        let dial = connect(&mut c, "dial", ModuleKind::Dial);
        let events = publish(&mut c, "one", Connection(1));
        let at = Instant::now();
        c.input("dial", InputReport::DialTurn(Rotation::Clockwise), at);
        complete(&dial, at);
        c.input("dial", InputReport::DialButton { pressed: true }, at + Duration::from_secs(1));
        assert_eq!(events.try_recv().unwrap().session_id, "s2");
        assert_eq!(c.shown_status, None);
        assert_eq!(c.sources.registry.recent().len(), 1);
    }

    #[test]
    fn navigation_cannot_shadow_configured_actions() {
        for extra in ["press", "release", "long_press"] {
            let key = CONFIG.replace("index = 0", &format!("index = 0\n{extra} = {{ page = \"next\" }}"));
            assert!(Config::parse(&key, std::path::Path::new(".")).unwrap_err().to_string().contains("agent_session"));
            let text = format!("{CONFIG}\n{extra} = {{ page = \"next\" }}");
            assert!(Config::parse(&text, std::path::Path::new(".")).unwrap_err().to_string().contains("agent_session"));
        }
    }

    #[test]
    fn project_filters_apply_before_slot_and_keep_the_child_binding() {
        let mut sources = Sources::default();
        let owner = Connection(7);
        let register =
            Method::RegisterSessionSource { version: 2, provider: "test".into(), instance: "one".into(), label: "Tests".into() };
        let Accepted::Registered { lease, .. } = sources.registry.apply(owner, register).unwrap() else { panic!() };
        let rows = serde_json::json!([
            {"id":"a","title":"Other","project_id":"q","state":"waiting"},
            {"id":"child","title":"Test","project_id":"p","parent_id":"root","state":"waiting","activity":"Needs input"},
            {"id":"grandchild","title":"Lint","project_id":"p","parent_id":"child","state":"running"},
            {"id":"root","title":"Build","project_id":"p","state":"running"}
        ]);
        let replace =
            Method::ReplaceSessionTree { lease, revision: 1, sessions: serde_json::from_value(rows).unwrap(), visits: vec![] };
        sources.registry.apply(owner, replace).unwrap();
        let widget = |project: &str, view, slot| Widget::AgentSession {
            provider: Some("test".into()),
            instance: Some("one".into()),
            project_id: Some(project.into()),
            view,
            slot,
            navigate: true,
        };
        let colors = StatusLeds::default();
        let shown = |sources: &Sources, project: &str, view, slot| {
            sources.card(&widget(project, view, slot), &colors).map(|(card, binding)| {
                let LiveData::Card { name, sub, .. } = card else { panic!() };
                let row = sources.registry.rows().find(|r| Some(&r.binding) == binding.as_ref()).unwrap();
                (name, sub, row.session.id.clone())
            })
        };
        let row = |name: &str, sub: &str, id: &str| Some((name.into(), sub.into(), id.into()));
        assert_eq!(shown(&sources, "p", SessionView::All, 0), row("Build", "Running", "root"));
        assert_eq!(shown(&sources, "p", SessionView::All, 1), row("› Test", "Needs input", "child"));
        assert_eq!(shown(&sources, "p", SessionView::All, 2), row("›2 Lint", "Running", "grandchild"));
        assert_eq!(shown(&sources, "p", SessionView::Attention, 0), row("› Test", "Needs input", "child"));
        assert_eq!(shown(&sources, "q", SessionView::Attention, 0), row("Other", "Waiting", "a"));
        assert_eq!(shown(&sources, "other", SessionView::All, 0), None);
        assert_eq!(shown(&sources, "p", SessionView::Recent, 0), None);

        // Scrolling one project leaves the others where they were.
        let scrolled = Filter {
            provider: Some("test".into()),
            instance: Some("one".into()),
            project_id: Some("p".into()),
            view: SessionView::All,
        };
        sources.offsets.insert(scrolled, 1);
        assert_eq!(shown(&sources, "p", SessionView::All, 0), row("› Test", "Needs input", "child"));
        assert_eq!(shown(&sources, "q", SessionView::All, 0), row("Other", "Waiting", "a"));
    }

    #[test]
    fn flat_sources_match_only_widgets_without_a_project() {
        let mut c = controller(CONFIG);
        let _events = publish(&mut c, "one", Connection(1));
        let widget = |project_id| Widget::AgentSession {
            provider: None,
            instance: None,
            project_id,
            view: SessionView::All,
            slot: 0,
            navigate: false,
        };
        let colors = StatusLeds::default();
        assert!(c.sources.card(&widget(None), &colors).is_some());
        assert!(c.sources.card(&widget(Some("p".into())), &colors).is_none());
    }
}
