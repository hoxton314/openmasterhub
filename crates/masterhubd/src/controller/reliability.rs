//! Exercise the controller at the worker channel boundary. A test can hold a
//! write completion even after the worker that received the command is gone.
use super::tests::controller;
use super::*;
use std::sync::OnceLock;
use std::sync::mpsc::{channel, sync_channel};

const DESK: &str = r#"
backlight = { keypad = 48 }
[[profile]]
name = "Desk"
[[profile.page]]
name = "Main"
[[profile.page.key]]
index = 0
release = { page = "next" }
[[profile.page.key]]
index = 1
label = "Hold"
long_press = { page = "next" }
[[profile.page]]
name = "Other"
"#;

fn keypad(hub: &mut Controller) -> Receiver<DeviceCmd> {
    let (commands, rx) = channel();
    let info = ModuleInfo {
        kind: ModuleKind::Keypad,
        serial: "keys".into(),
        path: String::new(),
        usb_bus: None,
        usb_ports: None,
    };
    hub.handle(Msg::Connected {
        info,
        firmware: None,
        commands,
        needs_replug: false,
    });
    rx
}

fn unplug(hub: &mut Controller) {
    hub.handle(Msg::Disconnected {
        serial: "keys".into(),
    });
}

pub(super) fn question(hub: &mut Controller, claim: u64, jpeg: Arc<Vec<u8>>) {
    hub.handle(Msg::Claim {
        claim,
        name: "Agent question".into(),
        controls: Controls {
            keys: vec![5],
            dial: true,
            ..Default::default()
        },
        apps: vec![],
        priority: 100,
        pid: None,
        program: Some("OpenMasterHUB MCP".into()),
    });
    hub.handle(Msg::Frame {
        claim,
        target: 5,
        jpeg,
    });
}

fn complete_prompt(hub: &mut Controller, claim: u64, at: Instant) {
    let info = ModuleInfo { kind: ModuleKind::Dial, serial: "dial".into(), path: String::new(), usb_bus: None, usb_ports: None };
    let (commands, _rx) = channel();
    hub.handle(Msg::Connected { info, firmware: None, commands, needs_replug: false });
    let jpeg = hub.modules["keys"].shown[&5].clone();
    hub.handle(Msg::Frame { claim, target: TARGET_DIAL, jpeg });
    hub.modules["dial"].bindings[&TARGET_DIAL].1.set(at).unwrap();
}

fn pending_write(rx: &Receiver<DeviceCmd>) -> Arc<OnceLock<Instant>> {
    rx.try_iter()
        .find_map(|cmd| match cmd {
            DeviceCmd::Image {
                target: ImageTarget::Key(5),
                written: Some(done),
                ..
            } => Some(done),
            _ => None,
        })
        .expect("expected a new bound image for key 5")
}

#[test]
fn replug_replays_live_claim_but_requires_a_fresh_write() {
    let mut hub = controller(DESK);
    let old = keypad(&mut hub);
    let frame = hub.modules["keys"].shown[&1].clone();
    question(&mut hub, 7, frame.clone());
    let stale = pending_write(&old);
    drop(old);
    unplug(&mut hub);
    {
        let snapshot = hub.snapshot.lock().unwrap();
        assert!(snapshot.modules.is_empty());
        assert!(snapshot.displays.is_empty());
        assert_eq!(snapshot.claims.len(), 1);
    }

    let new = keypad(&mut hub);
    let current = pending_write(&new);
    assert_eq!(hub.snapshot.lock().unwrap().displays.len(), KEY_COUNT);
    assert_eq!(hub.modules["keys"].shown[&5], frame);
    let at = Instant::now();
    stale.set(at).unwrap();
    let later = at + Duration::from_secs(1);
    assert!(!hub.binding_ready("keys", 5, "question/7", later));
    current.set(at).unwrap();
    complete_prompt(&mut hub, 7, at);
    assert!(hub.binding_ready("keys", 5, "question/7", later));
}

#[test]
fn lost_claim_cannot_overwrite_or_arm_its_replacement() {
    let mut hub = controller(DESK);
    let keys = keypad(&mut hub);
    let frame = hub.modules["keys"].shown[&5].clone();
    question(&mut hub, 7, frame.clone());
    let stale = pending_write(&keys);
    hub.handle(Msg::Release { claim: 7 });
    question(&mut hub, 8, frame);
    let current = pending_write(&keys);
    hub.handle(Msg::Frame {
        claim: 7,
        target: 5,
        jpeg: Arc::new(vec![1]),
    });
    hub.handle(Msg::Release { claim: 7 });
    assert_eq!(hub.claims.owner(Control::Key(5)), Some(8));
    assert!(
        !keys
            .try_iter()
            .any(|cmd| matches!(cmd, DeviceCmd::Image { .. }))
    );
    let at = Instant::now();
    stale.set(at).unwrap();
    let later = at + Duration::from_secs(1);
    assert!(!hub.binding_ready("keys", 5, "question/8", later));
    current.set(at).unwrap();
    complete_prompt(&mut hub, 8, at);
    assert!(hub.binding_ready("keys", 5, "question/8", later));
    assert!(!hub.binding_ready("keys", 5, "question/7", later));
}

#[test]
fn unplug_during_wake_gesture_clears_held_key_and_restores_unclaimed_screen() {
    let mut hub = controller(DESK);
    let _old = keypad(&mut hub);
    let frame = hub.modules["keys"].shown[&5].clone();
    let claimed = hub.modules["keys"].shown[&1].clone();
    assert_ne!(claimed, frame);
    question(&mut hub, 7, claimed);
    hub.handle(Msg::Backlight {
        claim: 7,
        level: Some(12),
    });
    let (wake, requests) = sync_channel(1);
    hub.handle(Msg::DisplaySleep(Some(wake)));
    let down = InputReport::Keys(std::array::from_fn(|i| i == 0));
    hub.input("keys", down.clone(), Instant::now());
    assert_eq!(requests.try_recv(), Ok(()));
    unplug(&mut hub);
    hub.handle(Msg::Release { claim: 7 });
    let keys = keypad(&mut hub);
    assert!(matches!(keys.try_recv(), Ok(DeviceCmd::Backlight(0))));
    assert!(
        keys.try_iter()
            .all(|cmd| matches!(cmd, DeviceCmd::Output(_)))
    );
    assert!(hub.snapshot.lock().unwrap().displays.is_empty());

    hub.handle(Msg::DisplaySleep(None));
    let mut drawn = [false; KEY_COUNT];
    let mut brightness = None;
    for cmd in keys.try_iter() {
        match cmd {
            DeviceCmd::Image {
                target: ImageTarget::Key(i),
                written: None,
                ..
            } => drawn[i as usize] = true,
            DeviceCmd::Backlight(level) => brightness = Some(level),
            _ => {}
        }
    }
    assert!(drawn.into_iter().all(|shown| shown));
    assert_eq!(brightness, Some(48));
    assert_eq!(hub.modules["keys"].shown[&5], frame);
    // A release on the new worker must not be swallowed by the old wake press.
    let later = Instant::now() + Duration::from_secs(1);
    hub.input("keys", down, later);
    assert_eq!(hub.page, 0);
    hub.input(
        "keys",
        InputReport::Keys([false; KEY_COUNT]),
        later + Duration::from_millis(50),
    );
    assert_eq!(hub.page, 1);
}

#[test]
fn restart_restores_manual_setup_without_workers_claims_or_sleep() {
    let dir = std::env::temp_dir().join(format!("omh-restart-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let start = || {
        let text = crate::setups::tests::FIXTURE;
        let (actions, _) = channel();
        Controller::new(
            Config::parse(text, &dir).unwrap(),
            text.into(),
            dir.join("config.toml"),
            actions,
            Arc::default(),
            Arc::default(),
            Some(dir.join("state.json")),
        )
    };
    {
        let mut hub = start();
        hub.handle(Msg::SetSetup("Stream".into()));
        hub.handle(Msg::SetProfile("Desktop".into()));
        let _keys = keypad(&mut hub);
        let frame = hub.modules["keys"].shown[&5].clone();
        question(&mut hub, 7, frame);
        hub.handle(Msg::Backlight {
            claim: 7,
            level: Some(12),
        });
        hub.handle(Msg::DisplaySleep(Some(sync_channel(1).0)));
    }
    let mut hub = start();
    std::fs::remove_file(dir.join("state.json")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(hub.active_setup().name, "Stream");
    assert_eq!(hub.profile_name(), Some("Desktop"));
    assert!(!hub.power.asleep());
    assert!(hub.backlight.is_none());
    assert!(hub.modules.is_empty());
    assert!(hub.snapshot.lock().unwrap().displays.is_empty());
    assert_eq!(hub.claims.owner(Control::Key(5)), None);
    let keys = keypad(&mut hub);
    assert!(
        matches!(keys.try_recv(), Ok(DeviceCmd::Backlight(level)) if level == hub.config.backlight.of("keypad"))
    );
    assert_eq!(hub.modules["keys"].shown.len(), KEY_COUNT);
    assert!(hub.modules["keys"].bindings.is_empty());
}

#[test]
fn replug_cancels_pending_long_press_and_accepts_a_new_down_edge() {
    let mut hub = controller(DESK);
    let _old = keypad(&mut hub);
    let down = InputReport::Keys(std::array::from_fn(|i| i == 1));
    hub.input("keys", down.clone(), Instant::now());
    assert_eq!(hub.key_holds.len(), 1);
    unplug(&mut hub);
    let _new = keypad(&mut hub);
    let long = hub.long_press();
    hub.advance_key_holds(Instant::now() + long, long);
    assert_eq!(hub.page, 0);
    assert!(hub.key_holds.is_empty());

    hub.input("keys", down, Instant::now());
    hub.advance_key_holds(Instant::now() + long, long);
    assert_eq!(hub.page, 1);
}

/// Replay real input reports against the controller with a virtual clock.
/// Retain both command channels so each reconnect can check the power state.
#[test]
fn simulated_desk_survives_repeated_sleep_replug_and_wake_cycles() {
    let mut hub = controller(r#"
idle_minutes = 60
backlight = { keypad = 48, dial = 73 }
[[profile]]
name = "Desk"
[profile.dial]
cw = { page = "next" }
release = { page = "next" }
[[profile.page]]
name = "First"
[[profile.page.key]]
index = 0
release = { page = "next" }
[[profile.page]]
name = "Second"
[[profile.page.key]]
index = 0
release = { page = "next" }
"#);
    let dial = |hub: &mut Controller| {
        let (commands, rx) = channel();
        let info = ModuleInfo { kind: ModuleKind::Dial, serial: "dial".into(), path: String::new(), usb_bus: None, usb_ports: None };
        hub.handle(Msg::Connected { info, commands, firmware: None, needs_replug: false });
        rx
    };
    let brightness = |rx: &Receiver<DeviceCmd>| rx.try_iter().filter_map(|cmd| match cmd {
        DeviceCmd::Backlight(level) => Some(level),
        _ => None,
    }).last();
    let mut keys = keypad(&mut hub);
    let mut screen = dial(&mut hub);
    let turn = InputReport::DialTurn(Rotation::Clockwise);
    let key = |pressed| InputReport::Keys(std::array::from_fn(|i| i == 0 && pressed));
    for cycle in 0..6 {
        let before = hub.page;
        let due = hub.power.deadline.unwrap();
        hub.advance_timers(due);
        assert_eq!(brightness(&keys), Some(0));
        assert_eq!(brightness(&screen), Some(0));
        unplug(&mut hub);
        hub.handle(Msg::Disconnected { serial: "dial".into() });
        hub.input("dial", turn.clone(), due);
        hub.input("keys", key(true), due);
        assert!(hub.power.asleep());
        keys = keypad(&mut hub);
        screen = dial(&mut hub);
        assert_eq!(brightness(&keys), Some(0));
        assert_eq!(brightness(&screen), Some(0));
        let at = |ms| due + Duration::from_millis(ms);
        match cycle % 3 {
            0 => {
                for ms in [0, 150, 300, 450] {
                    hub.input("dial", turn.clone(), at(ms));
                }
            }
            1 => {
                hub.input("keys", key(true), due);
                hub.input("keys", key(false), at(600));
            }
            _ => {
                hub.input("dial", InputReport::DialButton { pressed: true }, due);
                hub.input("dial", InputReport::DialButton { pressed: false }, at(600));
            }
        }
        assert_eq!(brightness(&keys), Some(48));
        assert_eq!(brightness(&screen), Some(73));
        assert_eq!(hub.page, before, "wake gesture on cycle {cycle}");
        if cycle % 2 == 0 {
            hub.input("dial", turn.clone(), at(1000));
        } else {
            hub.input("keys", key(true), at(1000));
            hub.input("keys", key(false), at(1050));
        }
        assert_ne!(hub.page, before, "fresh input on cycle {cycle}");
    }
}
