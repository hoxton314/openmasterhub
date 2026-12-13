//! Display power is independent of profiles, live claims and the action pause switch.
use super::*;
use std::collections::HashSet;
use std::sync::mpsc::SyncSender;

#[derive(Default)]
pub(super) struct Power {
    wake: Option<SyncSender<()>>,
    // A button can stay held long after the monitor powers back on.
    held: HashSet<(String, Control)>,
    ignore_until: Option<Instant>,
    gesture: Option<(Control, Instant)>,
}

impl Power {
    pub(super) fn asleep(&self) -> bool {
        self.wake.is_some()
    }

    pub(super) fn disconnect(&mut self, serial: &str) {
        self.held.retain(|(s, _)| s != serial);
    }

    pub(super) fn consume(&mut self, serial: &str, control: Control, event: &str, at: Instant, initial: bool) -> bool {
        if event == "up" {
            // Preserve releases for presses already delivered before sleep.
            return self.held.remove(&(serial.to_owned(), control));
        }
        let waking = self.ignore_until.is_some_and(|until| at < until)
            || self.gesture.is_some_and(|(source, until)| source == control && at < until);
        if !waking && !self.asleep() {
            return false;
        }
        if event == "down" {
            self.held.insert((serial.to_owned(), control));
        }
        // A fader's first absolute report on connect is not user activity.
        if !initial {
            if let Some(wake) = &self.wake {
                let _ = wake.try_send(());
            }
            // Consume the rest of a rolling/turning gesture across the wake edge.
            if event != "down" {
                self.gesture = Some((control, at + Duration::from_millis(250)));
            }
        }
        true
    }
}

impl Controller {
    #[cfg(target_os = "linux")]
    pub(super) fn display_sleep(&mut self, wake: Option<SyncSender<()>>) {
        let sleeping = wake.is_some();
        self.power.wake = wake;
        if sleeping {
            log::info!("monitor power off: blanking hub");
            // A dial press cut off by sleep runs nothing: swallow its release too, or the
            // `release` binding would run alone.
            if self.dial_hold.take().is_some() {
                self.swallow_dial_up = true;
            }
            self.anims.clear();
            self.send_backlight();
            for m in self.modules.values() {
                Self::lights_off(m);
            }
        } else {
            log::info!("monitor power on: restoring hub");
            // Inputs already queued while dark must not execute after a redraw.
            self.power.ignore_until = Some(Instant::now() + Duration::from_millis(250));
            for m in self.modules.values_mut() {
                m.shown.clear();
            }
            self.refresh_all();
            for serial in self.modules.keys() {
                self.apply_leds(serial, true);
            }
            self.send_backlight();
        }
    }

    pub(super) fn lights_off(m: &Module) {
        let kind = m.info.kind;
        let reports: Vec<_> = (0..kind.led_count()).filter_map(|i| led_mode(kind, LedTarget::Index(i), LedMode::Off)).collect();
        if !reports.is_empty() {
            let _ = m.tx.send(DeviceCmd::Output(reports));
        }
    }

    pub(super) fn output_leds(&self, m: &Module, reports: Vec<Vec<u8>>) {
        if !self.power.asleep() {
            let _ = m.tx.send(DeviceCmd::Output(reports));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::controller::tests::controller;
    use std::sync::mpsc::{channel, sync_channel};

    fn connect(hub: &mut Controller, name: &str, kind: ModuleKind) -> Receiver<DeviceCmd> {
        let info = ModuleInfo { kind, serial: name.into(), path: String::new(), usb_bus: None, usb_ports: None };
        let (commands, rx) = channel();
        hub.handle(Msg::Connected { info, commands, firmware: None, needs_replug: false });
        rx
    }

    #[test]
    fn dark_until_wake_then_redraw_current_claims_and_restore_brightness() {
        let mut hub = controller(
            r#"
backlight = {keypad=48,dial=73}
[[profile]]
name="Desk"
[[profile.page]]
name="Main"
"#,
        );
        let keys = connect(&mut hub, "keypad", ModuleKind::Keypad);
        let base = connect(&mut hub, "base", ModuleKind::Base);
        let frame = hub.modules["keypad"].shown[&1].clone();
        keys.try_iter().for_each(drop);
        base.try_iter().for_each(drop);
        let (wake, rx) = sync_channel(1);
        hub.handle(Msg::DisplaySleep(Some(wake)));
        assert!(matches!(keys.try_recv(), Ok(DeviceCmd::Backlight(0))));
        let off = led_mode(ModuleKind::Base, LedTarget::Index(0), LedMode::Off).unwrap();
        assert!(matches!(base.try_recv(),Ok(DeviceCmd::Output(v)) if v==vec![off]));
        let dial = connect(&mut hub, "dial", ModuleKind::Dial);
        assert!(matches!(dial.try_recv(), Ok(DeviceCmd::Backlight(0))));
        hub.handle(Msg::Claim {
            claim: 3,
            name: "question".into(),
            controls: Controls { keys: vec![1], dial: true, ..Default::default() },
            apps: vec![],
            priority: 10,
            pid: None,
            program: None,
        });
        hub.handle(Msg::Frame { claim: 3, target: 1, jpeg: frame.clone() });
        hub.handle(Msg::Backlight { claim: 3, level: Some(20) });
        hub.send_base_color(Rgb::new(255, 0, 0));
        assert!(base.try_recv().is_err());
        assert!(keys.try_iter().all(|cmd| matches!(cmd, DeviceCmd::Backlight(0))));
        assert!(dial.try_iter().all(|cmd| matches!(cmd, DeviceCmd::Backlight(0))));
        assert!(rx.try_recv().is_err());
        hub.handle(Msg::DisplaySleep(None));
        let cmds = keys.try_iter().collect::<Vec<_>>();
        assert_eq!(cmds.len(), 16);
        assert!(matches!(cmds.last(), Some(DeviceCmd::Backlight(20))));
        assert!(
            cmds.iter().any(|cmd| matches!(cmd,DeviceCmd::Image{target:ImageTarget::Key(1),jpeg,..} if Arc::ptr_eq(jpeg,&frame)))
        );
        assert!(matches!(dial.try_recv(), Ok(DeviceCmd::Image { target: ImageTarget::Dial, .. })));
        assert!(matches!(dial.try_recv(), Ok(DeviceCmd::Backlight(20))));
        assert!(matches!(base.try_recv(), Ok(DeviceCmd::Output(_))));
        hub.handle(Msg::Release { claim: 3 });
        assert_eq!(hub.backlight_of(ModuleKind::Keypad), 48);
        assert_eq!(hub.backlight_of(ModuleKind::Dial), 73);
    }

    #[test]
    fn wake_press_and_late_release_never_switch_pages() {
        let mut hub = controller(
            r#"
[[profile]]
name="Desk"
[[profile.page]]
name="Main"
[[profile.page.key]]
index=0
press={page="next"}
release={page="next"}
[[profile.page]]
name="Other"
"#,
        );
        let _keys = connect(&mut hub, "keys", ModuleKind::Keypad);
        let (wake, rx) = sync_channel(1);
        hub.handle(Msg::DisplaySleep(Some(wake)));
        let pressed = InputReport::Keys(std::array::from_fn(|i| i == 0));
        hub.input("keys", pressed.clone(), Instant::now());
        assert_eq!(rx.try_recv(), Ok(()));
        assert_eq!(hub.page, 0);
        hub.handle(Msg::DisplaySleep(None));
        let later = Instant::now() + Duration::from_secs(4);
        hub.input("keys", InputReport::Keys([false; KEY_COUNT]), later);
        assert_eq!(hub.page, 0);
        hub.input("keys", pressed, later);
        assert_eq!(hub.page, 1);
    }

    #[test]
    fn dial_press_cut_off_by_sleep_runs_nothing_on_release() {
        let mut hub = controller(
            r#"
[[profile]]
name="Desk"
dial={release={page="next"},long_press={profile="Desk"}}
[[profile.page]]
name="Main"
[[profile.page]]
name="Other"
"#,
        );
        let _dial = connect(&mut hub, "dial", ModuleKind::Dial);
        let at = Instant::now();
        hub.input("dial", InputReport::DialButton { pressed: true }, at);
        assert!(hub.dial_hold.is_some());
        let (wake, _rx) = sync_channel(1);
        hub.handle(Msg::DisplaySleep(Some(wake)));
        hub.input("dial", InputReport::DialButton { pressed: false }, at + Duration::from_millis(300));
        assert_eq!(hub.page, 0);
        // The next press after waking works as usual.
        hub.handle(Msg::DisplaySleep(None));
        let later = at + Duration::from_secs(4);
        hub.input("dial", InputReport::DialButton { pressed: true }, later);
        hub.input("dial", InputReport::DialButton { pressed: false }, later);
        assert_eq!(hub.page, 1);
    }

    #[test]
    fn turns_buttons_and_faders_wake_without_activating_controls() {
        let mut hub = controller("[[profile]]\nname='Desk'");
        let (wake, rx) = sync_channel(1);
        hub.handle(Msg::DisplaySleep(Some(wake)));
        let at = Instant::now();
        for (name, kind, report) in [
            ("dial", ModuleKind::Dial, InputReport::DialButton { pressed: true }),
            ("encoder", ModuleKind::Dial, InputReport::DialTurn(Rotation::Clockwise)),
            ("roller", ModuleKind::Roller, InputReport::Rollers { left: Some(Roll::Away), right: None }),
            ("knobs", ModuleKind::Knob, InputReport::KnobButtons([true, false, false])),
            ("volume", ModuleKind::Knob, InputReport::KnobTurn([None, None, Some(Rotation::Clockwise)])),
            ("sliders", ModuleKind::Fader, InputReport::Faders([0, 0, 0, 42, 0])),
        ] {
            let _module = connect(&mut hub, name, kind);
            if kind == ModuleKind::Fader {
                hub.input(name, InputReport::Faders([0; 5]), at);
                assert!(rx.try_recv().is_err());
            }
            hub.input(name, report, at);
            assert_eq!(rx.try_recv(), Ok(()), "{name}");
        }
        hub.handle(Msg::DisplaySleep(None));
        assert!(hub.power.consume("dial", Control::Dial, "up", at + Duration::from_secs(1), false));
        assert!(hub.power.consume("roller", Control::Roller(0), "away", at, false));
        assert!(!hub.power.consume("roller", Control::Roller(0), "away", at + Duration::from_secs(1), false));
    }
}
