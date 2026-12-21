//! Linux test-only replay at the decoded report / DeviceCmd boundary.
use super::*;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{OnceLock, mpsc::channel};

// Deliberately closed profile. Scripts never supply actions, paths or config.
const PROFILE: &str = r#"
idle_minutes = 1
long_press_ms = 500
backlight = { keypad = 48, dial = 73 }
[[profile]]
name = "Simulation"
[profile.dial]
cw = { page = "next" }
ccw = { page = "next" }
release = { page = "next" }
[[profile.page]]
name = "First"
[[profile.page.key]]
index = 0
release = { page = "next" }
[[profile.page.key]]
index = 1
label = "Hold"
long_press = { page = "next" }
[[profile.page]]
name = "Second"
[[profile.page.key]]
index = 0
release = { page = "next" }
[[profile.module]]
serial = "keys-2"
[[profile.module.page]]
name = "Local first"
[[profile.module.page.key]]
index = 0
label = "A"
release = { page = "next" }
[[profile.module.page]]
name = "Local second"
[[profile.module.page.key]]
index = 0
label = "B"
release = { page = "next" }
"#;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Device {
    Base,
    Keys,
    Dial,
    Knobs,
    Rollers,
    Faders,
}

impl Device {
    // Synthetic paths below two sibling USB hubs. Let publish_modules resolve membership.
    fn fixture(self) -> (&'static str, ModuleKind, [u8; 3]) {
        match self {
            Self::Base => ("base", ModuleKind::Base, [1, 4, 4]),
            Self::Keys => ("keys", ModuleKind::Keypad, [1, 2, 2]),
            Self::Dial => ("dial", ModuleKind::Dial, [1, 3, 4]),
            Self::Knobs => ("knobs", ModuleKind::Knob, [1, 4, 2]),
            Self::Rollers => ("rollers", ModuleKind::Roller, [1, 1, 2]),
            Self::Faders => ("faders", ModuleKind::Fader, [1, 1, 3]),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Detent {
    Cw,
    Ccw,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Away,
    Toward,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    SelectBase(u8),
    Connect(Device),
    Disconnect(Device),
    Wait(u64),
    Keys {
        down: Vec<usize>,
        #[serde(default)]
        age_ms: u64,
    },
    Button {
        pressed: bool,
        #[serde(default)]
        age_ms: u64,
    },
    Turn {
        clockwise: bool,
        #[serde(default)]
        age_ms: u64,
    },
    KnobTurn {
        turns: [Option<Detent>; 3],
        #[serde(default)]
        age_ms: u64,
    },
    KnobButtons {
        pressed: [bool; 3],
        #[serde(default)]
        age_ms: u64,
    },
    Rollers {
        rolls: [Option<Direction>; 2],
        #[serde(default)]
        age_ms: u64,
    },
    Faders {
        positions: [u8; 5],
        #[serde(default)]
        age_ms: u64,
    },
    Sleep(bool),
    Claim(u64),
    Frame {
        claim: u64,
        source_key: u8,
    },
    Question(u64),
    Release(u64),
    Complete(u64),
}

struct Simulator {
    hub: Controller,
    slot: u8,
    workers: BTreeMap<String, Receiver<DeviceCmd>>,
    inputs: Receiver<InputMsg>,
    start: Instant,
    elapsed: u64,
    next_write: u64,
    // A worker disappearing must not invalidate a queued completion.
    pending: BTreeMap<u64, Arc<OnceLock<Instant>>>,
    wake: Option<Receiver<()>>,
}

impl Simulator {
    fn new() -> Self {
        let mut hub = tests::controller(PROFILE);
        let (tx, inputs) = channel();
        *hub.events.input_tap.lock().unwrap() = Some(tx);
        let start = Instant::now();
        hub.simulated_time = Some(start);
        hub.power.deadline = Some(start + Duration::from_secs(60));
        Self {
            hub,
            slot: 1,
            workers: BTreeMap::new(),
            inputs,
            start,
            elapsed: 0,
            next_write: 1,
            pending: BTreeMap::new(),
            wake: None,
        }
    }

    fn serial(&self, device: Device) -> String {
        let name = device.fixture().0;
        if self.slot == 1 {
            name.into()
        } else {
            format!("{name}-{}", self.slot)
        }
    }

    fn input(&mut self, device: Device, report: InputReport, age: u64) -> Result<()> {
        let captured = self
            .elapsed
            .checked_sub(age)
            .context("input predates replay")?;
        self.hub.handle(Msg::Input {
            serial: self.serial(device),
            report,
            at: self.start + Duration::from_millis(captured),
        });
        Ok(())
    }

    fn apply(&mut self, step: Step) -> Result<Value> {
        let mut row = json!({"step": step});
        match step {
            Step::SelectBase(slot) => {
                ensure!((1..=2).contains(&slot), "select base 1 or 2");
                self.slot = slot;
            }
            Step::Connect(device) => {
                let serial = self.serial(device);
                ensure!(
                    !self.workers.contains_key(&serial),
                    "{serial} already connected"
                );
                let (_, kind, socket) = device.fixture();
                let mut ports = vec![self.slot];
                ports.extend(socket);
                let (commands, rx) = channel();
                self.workers.insert(serial.clone(), rx);
                let info = ModuleInfo {
                    kind,
                    serial,
                    path: String::new(),
                    usb_bus: Some("1".into()),
                    usb_ports: Some(ports),
                };
                self.hub.handle(Msg::Connected {
                    info,
                    firmware: None,
                    commands,
                    needs_replug: false,
                });
            }
            Step::Disconnect(device) => {
                let serial = self.serial(device);
                self.workers
                    .remove(&serial)
                    .context("already disconnected")?;
                self.hub.handle(Msg::Disconnected { serial });
            }
            Step::Wait(ms) => {
                self.elapsed = self.elapsed.checked_add(ms).context("time overflow")?;
                let now = self
                    .start
                    .checked_add(Duration::from_millis(self.elapsed))
                    .context("invalid time")?;
                self.hub.simulated_time = Some(now);
                self.hub.advance_timers(now);
            }
            Step::Keys { down, age_ms } => {
                let mut state = [false; KEY_COUNT];
                for i in down {
                    *state.get_mut(i).context("key out of range")? = true;
                }
                self.input(Device::Keys, InputReport::Keys(state), age_ms)?;
            }
            Step::Button { pressed, age_ms } => {
                self.input(Device::Dial, InputReport::DialButton { pressed }, age_ms)?
            }
            Step::Turn { clockwise, age_ms } => {
                let rotation = if clockwise {
                    Rotation::Clockwise
                } else {
                    Rotation::CounterClockwise
                };
                self.input(Device::Dial, InputReport::DialTurn(rotation), age_ms)?;
            }
            Step::KnobTurn { turns, age_ms } => {
                let turns = turns.map(|turn| {
                    turn.map(|d| match d {
                        Detent::Cw => Rotation::Clockwise,
                        Detent::Ccw => Rotation::CounterClockwise,
                    })
                });
                self.input(Device::Knobs, InputReport::KnobTurn(turns), age_ms)?;
            }
            Step::KnobButtons { pressed, age_ms } => {
                self.input(Device::Knobs, InputReport::KnobButtons(pressed), age_ms)?;
            }
            Step::Rollers { rolls, age_ms } => {
                let [left, right] = rolls.map(|roll| {
                    roll.map(|d| match d {
                        Direction::Away => Roll::Away,
                        Direction::Toward => Roll::Toward,
                    })
                });
                self.input(
                    Device::Rollers,
                    InputReport::Rollers { left, right },
                    age_ms,
                )?;
            }
            Step::Faders { positions, age_ms } => {
                ensure!(
                    positions.iter().all(|&v| v <= 100),
                    "fader position exceeds 100"
                );
                self.input(Device::Faders, InputReport::Faders(positions), age_ms)?;
            }
            Step::Sleep(sleeping) => {
                let wake = sleeping.then(|| {
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);
                    self.wake = Some(rx);
                    tx
                });
                self.hub.handle(Msg::DisplaySleep(wake));
            }
            Step::Claim(claim) => self.hub.handle(Msg::Claim {
                claim,
                name: "Synthetic surface".into(),
                controls: Controls {
                    keys: vec![5],
                    dial: true,
                    knobs: vec![2],
                    rollers: vec![1],
                    faders: vec![0],
                    ..Default::default()
                },
                apps: vec![],
                priority: 10,
                pid: None,
                program: None,
            }),
            Step::Frame { claim, source_key } => {
                let jpeg = self
                    .hub
                    .modules
                    .get(&self.serial(Device::Keys))
                    .and_then(|m| m.shown.get(&source_key))
                    .context("source key is not displayed")?
                    .clone();
                self.hub.handle(Msg::Frame {
                    claim,
                    target: 5,
                    jpeg,
                });
            }
            Step::Question(claim) => {
                let frame = |serial: &str, target| {
                    self.hub.modules.get(serial)?.shown.get(&target).cloned()
                };
                let key = frame(&self.serial(Device::Keys), 1).context("need lit keypad")?;
                let dial =
                    frame(&self.serial(Device::Dial), TARGET_DIAL).context("need lit dial")?;
                reliability::question(&mut self.hub, claim, key);
                self.hub.handle(Msg::Frame {
                    claim,
                    target: TARGET_DIAL,
                    jpeg: dial,
                });
            }
            Step::Release(claim) => self.hub.handle(Msg::Release { claim }),
            Step::Complete(id) => {
                let done = self
                    .pending
                    .remove(&id)
                    .context("unknown or completed write")?;
                ensure!(done.set(self.hub.gesture_time()).is_ok(), "already written");
            }
        }
        let mut commands = Vec::new();
        for (serial, rx) in &self.workers {
            for cmd in rx.try_iter() {
                let mut out = match cmd {
                    DeviceCmd::Backlight(level) => json!({"backlight": level}),
                    DeviceCmd::Output(reports) => json!({"reports": reports}),
                    DeviceCmd::Image {
                        target,
                        jpeg,
                        written,
                    } => {
                        let id = written.map(|done| {
                            let id = self.next_write;
                            self.next_write += 1;
                            self.pending.insert(id, done);
                            id
                        });
                        let mut image = json!({"target": format!("{target:?}"), "bytes": jpeg.len(),
                               "sha256": format!("{:x}", Sha256::digest(&*jpeg)), "write": id});
                        if std::env::var_os("MASTERHUB_INCLUDE_JPEG").is_some() {
                            use base64::Engine as _;
                            image["jpeg"] =
                                json!(base64::engine::general_purpose::STANDARD.encode(&*jpeg));
                        }
                        image
                    }
                };
                out["serial"] = json!(serial);
                commands.push(out);
            }
        }
        row["selected_base"] = json!(self.slot);
        row["bases"] = json!(
            self.hub
                .modules
                .iter()
                .map(|(s, m)| (s, &m.base))
                .collect::<BTreeMap<_, _>>()
        );
        row["keypad_pages"] = json!(
            self.hub
                .serials_of(ModuleKind::Keypad)
                .into_iter()
                .map(|s| {
                    let page = if self.hub.lane(&s).is_some() {
                        self.hub.lane_pages.get(&s).map_or(0, |(page, _)| *page)
                    } else {
                        self.hub.page
                    };
                    (s, page)
                })
                .collect::<BTreeMap<_, _>>()
        );
        row["ms"] = json!(self.elapsed);
        row["commands"] = json!(commands);
        row["inputs"] = json!(self.inputs.try_iter().collect::<Vec<_>>());
        row["owner"] = json!(self.hub.claims.owner(Control::Key(5)));
        row["page"] = json!(self.hub.page);
        row["asleep"] = json!(self.hub.power.asleep());
        row["wake"] = json!(self.wake.as_ref().is_some_and(|rx| rx.try_recv().is_ok()));
        row["pending"] = json!(self.pending.keys().collect::<Vec<_>>());
        row["connected"] = json!(self.workers.keys().collect::<Vec<_>>());
        Ok(row)
    }
}

fn replay(script: &str) -> Result<Vec<Value>> {
    let steps: Vec<Step> = serde_json::from_str(script)?;
    let mut sim = Simulator::new();
    steps
        .into_iter()
        .enumerate()
        .map(|(i, step)| sim.apply(step).with_context(|| format!("step {}", i + 1)))
        .collect()
}

#[test]
#[ignore = "explicit local scenario replay"]
fn run_script() -> Result<()> {
    let path = std::env::var_os("MASTERHUB_SCENARIO").context("set MASTERHUB_SCENARIO")?;
    for row in replay(&std::fs::read_to_string(path)?)? {
        println!("{row}");
    }
    Ok(())
}

#[test]
fn late_write_and_queued_press_cannot_answer() -> Result<()> {
    let rows = replay(include_str!(
        "../../../../examples/simulator/reconnect.json"
    ))?;
    assert_eq!(rows[5]["pending"], json!([1, 2, 3]));
    assert_eq!(rows[8]["pending"], json!([3]));
    assert!(rows[..15].iter().all(|row| row["inputs"] == json!([])));
    let accepted: Vec<_> = rows
        .iter()
        .flat_map(|row| row["inputs"].as_array().unwrap())
        .collect();
    assert_eq!(accepted.len(), 2);
    assert_eq!(accepted[0]["control"], "key");
    assert_eq!(accepted[1]["control"], "dial");
    assert!(
        accepted
            .iter()
            .all(|input| input["claim"] == 7 && input["event"] == "down")
    );
    Ok(())
}

#[test]
fn idle_and_monitor_wake_consume_the_gesture() -> Result<()> {
    let rows = replay(include_str!("../../../../examples/simulator/power.json"))?;
    assert_eq!(rows[2]["asleep"], true);
    assert_eq!(rows[3]["asleep"], false);
    assert_eq!(rows[3]["page"], 0);
    assert_eq!(rows[5]["page"], 1);
    assert_eq!(rows[8]["commands"][0]["backlight"], 0);
    assert_eq!(rows[9]["wake"], true);
    assert_eq!(rows[12]["page"], 1);
    assert_eq!(rows[14]["page"], 0);
    Ok(())
}

#[test]
fn reconnect_cancels_hold_and_resets_edges() -> Result<()> {
    let rows = replay(
        r#"[
        {"connect":"keys"}, {"keys":{"down":[1]}}, {"wait":490},
        {"disconnect":"keys"}, {"connect":"keys"}, {"wait":500},
        {"keys":{"down":[1]}}, {"wait":499}, {"wait":1}, {"keys":{"down":[]}}
    ]"#,
    )?;
    assert!(rows[..8].iter().all(|row| row["page"] == 0));
    assert_eq!(rows[8]["page"], 1);
    assert_eq!(rows[9]["page"], 1);
    Ok(())
}

#[test]
fn rejects_invalid_steps_and_external_actions() {
    for script in [
        r#"[{"select_base":0}]"#,
        r#"[{"select_base":3}]"#,
        r#"[{"faders":{"positions":[0,0,0,0,101]}}]"#,
        r#"[{"faders":{"positions":[0,0,0,0]}}]"#,
        r#"[{"knob_buttons":{"pressed":[true,false]}}]"#,
        r#"[{"knob_turn":{"turns":["away",null,null]}}]"#,
        r#"[{"rollers":{"rolls":[null,"cw"]}}]"#,
        r#"[{"rollers":{"rolls":[null,"away"],"age_ms":1}}]"#,
        r#"[{"keys":{"down":[15]}}]"#,
        r#"[{"complete":1}]"#,
        r#"[{"connect":"dial"},{"connect":"dial"}]"#,
        r#"[{"button":{"pressed":true,"age_ms":1}}]"#,
        r#"[{"run_action":"anything"}]"#,
        r#"[{"keys":{"down":[],"command":"anything"}}]"#,
    ] {
        assert!(replay(script).is_err(), "{script}");
    }
}

#[test]
fn stale_surface_frame_and_release_leave_replacement_intact() -> Result<()> {
    let rows = replay(
        r#"[
        {"connect":"keys"}, {"connect":"dial"}, {"claim":10},
        {"frame":{"claim":10,"source_key":1}}, {"release":10},
        {"claim":11}, {"frame":{"claim":11,"source_key":1}},
        {"frame":{"claim":10,"source_key":0}}, {"release":10},
        {"turn":{"clockwise":true}}
    ]"#,
    )?;
    assert_eq!(rows[7]["commands"], json!([]));
    assert_eq!(rows[8]["owner"], 11);
    assert_eq!(rows[9]["inputs"][0]["claim"], 11);
    assert_eq!(rows[9]["page"], 0);
    Ok(())
}

// Compare the complete ordered stream, including which step delivered each event.
fn events(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .enumerate()
        .flat_map(|(i, row)| {
            row["inputs"].as_array().unwrap().iter().map(move |e| {
                json!([
                    i,
                    e["serial"],
                    e["control"],
                    e["index"],
                    e["event"],
                    e["value"],
                    e["claim"]
                ])
            })
        })
        .collect()
}

#[test]
fn control_edges_deltas_and_claim_routing() -> Result<()> {
    let rows = replay(include_str!("../../../../examples/simulator/controls.json"))?;
    assert_eq!(
        events(&rows),
        vec![
            json!([4, "knobs", "knob", 0, "cw", null, null]),
            json!([4, "knobs", "knob", 2, "ccw", null, 42]),
            json!([5, "knobs", "knob", 1, "down", null, null]),
            json!([5, "knobs", "knob", 2, "down", null, 42]),
            json!([7, "knobs", "knob", 2, "up", null, 42]),
            json!([8, "rollers", "roller", 0, "toward", null, null]),
            json!([8, "rollers", "roller", 1, "away", null, 42]),
            json!([9, "faders", "fader", 0, "move", 0, 42]),
            json!([9, "faders", "fader", 1, "move", 25, null]),
            json!([9, "faders", "fader", 2, "move", 50, null]),
            json!([9, "faders", "fader", 3, "move", 75, null]),
            json!([9, "faders", "fader", 4, "move", 100, null]),
            json!([11, "faders", "fader", 0, "move", 1, 42]),
            json!([11, "faders", "fader", 4, "move", 99, null]),
            json!([13, "knobs", "knob", 2, "cw", null, null]),
            json!([14, "rollers", "roller", 1, "toward", null, null]),
            json!([15, "faders", "fader", 0, "move", 2, null]),
        ]
    );
    Ok(())
}

#[test]
fn two_bases_isolate_pages_edges_and_fader_history() -> Result<()> {
    let rows = replay(include_str!("../../../../examples/simulator/bases.json"))?;
    assert_eq!(
        rows[10]["bases"],
        json!({
            "base":"base","keys":"base","knobs":"base","faders":"base",
            "base-2":"base-2","keys-2":"base-2","knobs-2":"base-2","faders-2":"base-2"
        })
    );
    assert_eq!(rows[11]["inputs"][0]["serial"], "knobs-2");
    assert_eq!(rows[11]["inputs"][0]["event"], "down");
    assert_eq!(rows[12]["inputs"].as_array().unwrap().len(), 5);
    assert!(
        rows[12]["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["serial"] == "faders-2")
    );
    assert_eq!(rows[13]["keypad_pages"], json!({"keys":0,"keys-2":0}));
    assert_eq!(rows[14]["keypad_pages"], json!({"keys":0,"keys-2":1}));
    assert!(rows.iter().all(|row| row["page"] == 0));
    let redraw = rows[14]["commands"].as_array().unwrap();
    assert!(redraw.iter().any(|cmd| cmd.get("sha256").is_some()));
    assert!(redraw.iter().all(|cmd| cmd["serial"] == "keys-2"));
    assert_eq!(rows[16]["inputs"], json!([]));
    assert_eq!(
        rows[17]["bases"],
        json!({
            "base":"base","keys":"base","knobs":"base","faders":"base",
            "keys-2":null,"faders-2":null
        })
    );
    assert_eq!(rows[24]["bases"], rows[10]["bases"]);
    assert_eq!(
        events(&rows[19..]),
        vec![
            json!([1, "knobs", "knob", 0, "up", null, null]),
            json!([2, "faders", "fader", 2, "move", 31, null]),
            json!([6, "knobs-2", "knob", 0, "down", null, null]),
        ]
    );
    Ok(())
}

#[test]
fn stale_reports_and_wake_release_stay_suppressed() -> Result<()> {
    let rows = replay(include_str!("../../../../examples/simulator/stale.json"))?;
    assert_eq!(rows[4]["asleep"], true);
    assert_eq!(rows[4]["wake"], false);
    assert_eq!(rows[5]["wake"], true);
    assert_eq!(rows[9]["asleep"], false);
    assert_eq!(
        events(&rows),
        vec![
            json!([14, "rollers", "roller", 0, "away", null, null]),
            json!([15, "knobs", "knob", 1, "ccw", null, null]),
            json!([16, "faders", "fader", 4, "move", 51, null]),
        ]
    );
    Ok(())
}

#[test]
fn one_keypad_write_cannot_arm_the_other_base() -> Result<()> {
    let rows = replay(include_str!(
        "../../../../examples/simulator/partial-write.json"
    ))?;
    let writes: Vec<_> = rows[7]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|cmd| cmd["write"].is_number())
        .map(|cmd| json!([cmd["serial"], cmd["write"]]))
        .collect();
    assert_eq!(
        writes,
        vec![json!(["dial", 1]), json!(["keys", 2]), json!(["keys-2", 3])]
    );
    assert_eq!(rows[15]["pending"], json!([3]));
    assert_eq!(
        events(&rows),
        vec![
            json!([15, "keys", "key", 5, "down", null, 8]),
            json!([22, "keys-2", "key", 5, "down", null, 8]),
        ]
    );
    Ok(())
}

mod chaos;
