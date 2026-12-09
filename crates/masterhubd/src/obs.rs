//! OBS Studio over obs-websocket 5 (OBS 28 or newer): runs `obs` actions and keeps the state
//! that `obs` widgets show (program scene, recording, streaming, mutes).
//!
//! One thread owns the connection. It connects while the config uses OBS (or an action or the
//! app asks), retries with a backoff while OBS is closed, and follows OBS's events.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

use masterhub_core::config::{Mute, ObsAction, ObsRecord, ObsReplay, ObsSettings, ObsShow, ObsSwitch, VolumeChange};
use masterhub_core::ipc::ObsInfo;
use masterhub_core::render::LiveData;
use masterhub_proto::Rgb as Color;

use crate::controller::Msg;

/// Events: General, Config (scene collection switches), Scenes, Inputs and Outputs
/// (obs-websocket `EventSubscription`).
const EVENTS: u32 = 1 | 2 | 4 | 8 | 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a read waits for OBS while the thread also watches for actions.
const POLL: Duration = Duration::from_millis(15);
const MAX_BACKOFF: Duration = Duration::from_secs(15);
/// The shortest time between two scene switches from `scenes` steps; the steps of a fast dial
/// turn in between add up, so it jumps several scenes at once instead of piling up switches.
const SCENE_STEP_GAP: Duration = Duration::from_millis(150);
/// How long the scene asked for stays the base for the next step, while OBS has not yet
/// reported it as the program scene (it does when its transition starts).
const ASKED_FRESH: Duration = Duration::from_secs(2);

const RED: Color = Color::new(200, 30, 30);
const AMBER: Color = Color::new(200, 130, 0);
const TEAL: Color = Color::new(0, 130, 120);

enum Cmd {
    Run(ObsAction, Option<u8>),
    /// The `[obs]` settings and whether the config uses OBS.
    Configure(ObsSettings, bool),
    /// Someone looked (the app's `get_obs`): try to connect now if not connected.
    Poke,
}

struct Handle {
    tx: Sender<Cmd>,
    state: Mutex<State>,
}

static OBS: OnceLock<Handle> = OnceLock::new();

#[derive(Default)]
struct State {
    info: ObsInfo,
    record: Output,
    stream: Output,
    replay: bool,
    virtualcam: bool,
    muted: HashMap<String, bool>,
}

#[derive(Default, Clone, Copy)]
struct Output {
    active: bool,
    paused: bool,
    /// When it started, less the time it was paused.
    since: Option<Instant>,
    /// The time shown while paused.
    frozen: Duration,
}

impl Output {
    fn set(&mut self, active: bool, paused: bool, duration_ms: u64) {
        let d = Duration::from_millis(duration_ms);
        *self = Self { active, paused, since: Instant::now().checked_sub(d), frozen: d };
    }

    fn elapsed(&self) -> Duration {
        if self.paused { self.frozen } else { self.since.map(|s| s.elapsed()).unwrap_or_default() }
    }
}

/// Start the OBS thread; `wake` gets [`Msg::ObsChanged`] when what the widgets show changes.
pub fn spawn(wake: Sender<Msg>) {
    let (tx, rx) = channel();
    if OBS.set(Handle { tx, state: Mutex::new(State::default()) }).is_err() {
        return;
    }
    thread::Builder::new().name("obs".into()).spawn(move || run(rx, wake)).expect("spawn obs thread");
}

fn send(cmd: Cmd) {
    if let Some(h) = OBS.get() {
        let _ = h.tx.send(cmd);
    }
}

/// Run an action; `value` is a fader position for `{value}`.
pub fn run_action(action: ObsAction, value: Option<u8>) {
    if OBS.get().is_none() {
        log::error!("obs {action:?}: OBS support is not running");
    }
    send(Cmd::Run(action, value));
}

/// Apply the `[obs]` settings; `used`: connect and stay connected.
pub fn configure(settings: &ObsSettings, used: bool) {
    send(Cmd::Configure(settings.clone(), used));
}

/// The connection and OBS's lists, for `get_obs`.
pub fn info() -> ObsInfo {
    send(Cmd::Poke);
    OBS.get().map(|h| h.state.lock().unwrap().info.clone()).unwrap_or_default()
}

/// What an `obs` widget shows now.
pub fn live(show: ObsShow, name: Option<&str>) -> LiveData {
    let Some(h) = OBS.get() else { return offline() };
    let s = h.state.lock().unwrap();
    if !s.info.connected {
        return offline();
    }
    let lamp = |text: &str, caption: &str, lit: Option<Color>| LiveData::Lamp {
        text: text.to_owned(),
        caption: Some(caption.to_owned()),
        lit,
    };
    match show {
        ObsShow::Scene => match name {
            Some(n) => lamp(n, if s.info.scene.as_deref() == Some(n) { "LIVE" } else { "Scene" }, (s.info.scene.as_deref() == Some(n)).then_some(RED)),
            None => lamp(s.info.scene.as_deref().unwrap_or("-"), "Scene", None),
        },
        ObsShow::Record => match s.record {
            o if o.paused => lamp(&clock(o.elapsed()), "PAUSED", Some(AMBER)),
            o if o.active => lamp(&clock(o.elapsed()), "REC", Some(RED)),
            _ => lamp("REC", "off", None),
        },
        ObsShow::Stream => match s.stream {
            o if o.active => lamp(&clock(o.elapsed()), "LIVE", Some(RED)),
            _ => lamp("LIVE", "offline", None),
        },
        ObsShow::Replay => lamp("Replay", if s.replay { "on" } else { "off" }, s.replay.then_some(TEAL)),
        ObsShow::Virtualcam => lamp("Vcam", if s.virtualcam { "on" } else { "off" }, s.virtualcam.then_some(TEAL)),
        ObsShow::Mute => {
            let input = name.unwrap_or("");
            match s.muted.get(input) {
                Some(true) => lamp("MUTED", input, Some(RED)),
                Some(false) => lamp("ON", input, None),
                None => lamp("?", input, None),
            }
        }
    }
}

fn offline() -> LiveData {
    LiveData::Lamp { text: "OBS".into(), caption: Some("offline".into()), lit: None }
}

/// `m:ss`, or `h:mm:ss` from an hour.
fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let h = OBS.get().expect("obs state");
    f(&mut h.state.lock().unwrap())
}

// ───────────────────────────── thread ─────────────────────────────

fn run(rx: Receiver<Cmd>, wake: Sender<Msg>) {
    let mut settings = ObsSettings::default();
    let mut used = false;
    let mut conn: Option<Conn> = None;
    let mut next_try = Instant::now();
    let mut last_try: Option<Instant> = None;
    let mut backoff = Duration::from_secs(1);
    let mut last_error: Option<String> = None;
    // `scenes` steps not sent yet (+ next, - previous) and when the last switch went out.
    let mut steps: i64 = 0;
    let mut last_step: Option<Instant> = None;
    let changed = |wake: &Sender<Msg>| {
        let _ = wake.send(Msg::ObsChanged);
    };

    loop {
        let wait = if conn.is_some() { POLL } else { Duration::from_millis(250) };
        let mut cmds = Vec::new();
        match rx.recv_timeout(wait) {
            Ok(c) => cmds.push(c),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        cmds.extend(rx.try_iter());

        let mut actions = Vec::new();
        let mut poked = false;
        for c in cmds {
            match c {
                Cmd::Configure(s, u) => {
                    if s != settings || (!u && conn.is_some()) {
                        if conn.take().is_some() {
                            log::info!("OBS: disconnected (settings changed)");
                        }
                        with_state(|st| *st = State::default());
                        changed(&wake);
                        next_try = Instant::now();
                        backoff = Duration::from_secs(1);
                    }
                    settings = s;
                    used = u;
                }
                Cmd::Poke => poked = true,
                Cmd::Run(ObsAction::Scenes(dir), _) => steps += if dir == "prev" { -1 } else { 1 },
                Cmd::Run(a, v) => actions.push((a, v)),
            }
        }
        coalesce(&mut actions);

        let now = Instant::now();
        let recent = last_try.is_some_and(|t| now.duration_since(t) < Duration::from_secs(2));
        let asking = !actions.is_empty() || steps != 0;
        if conn.is_none() && ((used && now >= next_try) || ((poked || asking) && !recent)) {
            last_try = Some(now);
            match Conn::open(&settings) {
                Ok(mut c) => {
                    log::info!("OBS: connected to {}", settings.url());
                    last_error = None;
                    backoff = Duration::from_secs(1);
                    match c.load() {
                        Ok(()) => conn = Some(c),
                        Err(e) => log::warn!("OBS: {e:#}"),
                    }
                    changed(&wake);
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    // Retries fail the same way while OBS is closed: log each reason once.
                    if last_error.as_deref() != Some(msg.as_str()) {
                        log::info!("OBS: {msg}");
                        last_error = Some(msg.clone());
                    }
                    with_state(|st| st.info = ObsInfo { error: Some(msg), ..Default::default() });
                    next_try = now + backoff;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }

        let Some(c) = conn.as_mut() else {
            for (a, _) in actions {
                let why = with_state(|st| st.info.error.clone()).unwrap_or_else(|| "not connected".into());
                log::error!("obs {a:?}: OBS at {}: {why}", settings.url());
            }
            if std::mem::take(&mut steps) != 0 {
                log::error!("obs scenes: OBS at {}: not connected", settings.url());
            }
            continue;
        };
        for (a, v) in actions {
            if let Err(e) = c.run(&a, v) {
                log::error!("obs {a:?}: {e:#}");
            }
            if c.broken {
                break;
            }
        }
        if steps != 0 && !c.broken && last_step.is_none_or(|t| t.elapsed() >= SCENE_STEP_GAP) {
            if let Err(e) = c.step_scenes(std::mem::take(&mut steps)) {
                log::error!("obs scenes: {e:#}");
            }
            last_step = Some(Instant::now());
        }
        if !c.broken
            && let Err(e) = c.pump()
        {
            log::warn!("OBS: {e:#}");
        }
        if c.changed {
            c.changed = false;
            changed(&wake);
        }
        if c.broken {
            conn = None;
            let error = with_state(|st| {
                let e = st.info.error.take();
                *st = State::default();
                st.info.error = e.clone();
                e
            });
            log::info!("OBS: disconnected{}", error.map(|e| format!(" ({e})")).unwrap_or_default());
            changed(&wake);
            next_try = Instant::now() + backoff;
        }
    }
}

/// Keep only the newest `{value}` volume per input: fader drags send many.
fn coalesce(actions: &mut Vec<(ObsAction, Option<u8>)>) {
    let mut i = 0;
    while i < actions.len() {
        let later = matches!(&actions[i].0, ObsAction::Volume(v) if v.level.contains("{value}")
            && actions[i + 1..].iter().any(|(b, _)| matches!(b, ObsAction::Volume(w) if w.input == v.input && w.level == v.level)));
        if later {
            actions.remove(i);
        } else {
            i += 1;
        }
    }
}

// ───────────────────────────── connection ─────────────────────────────

struct Conn {
    ws: WebSocket<TcpStream>,
    next_id: u64,
    /// The program scene last asked for, until OBS confirms it.
    asked: Option<(String, Instant)>,
    /// The socket failed or OBS closed it.
    broken: bool,
    /// Widget state changed since the controller was last told.
    changed: bool,
    dirty_scenes: bool,
    dirty_inputs: bool,
    dirty_outputs: bool,
}

impl Conn {
    /// Connect, authenticate and identify.
    fn open(settings: &ObsSettings) -> Result<Self> {
        let url = settings.url().trim();
        let uri: tungstenite::http::Uri = url.parse().with_context(|| format!("{url:?} is not a ws:// address"))?;
        match uri.scheme_str() {
            Some("ws") => {}
            Some("wss") => bail!("wss:// is not supported; OBS's own server speaks ws://"),
            _ => bail!("{url:?}: expected ws://host:port"),
        }
        let host = uri.host().context("no host in the OBS address")?;
        let port = uri.port_u16().unwrap_or(4455);
        let addr = (host, port).to_socket_addrs()?.next().with_context(|| format!("cannot resolve {host}"))?;
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| match e.kind() {
            ErrorKind::ConnectionRefused => anyhow!("OBS is not running, or its WebSocket server is off"),
            _ => anyhow!("connecting to {addr}: {e}"),
        })?;
        stream.set_read_timeout(Some(CONNECT_TIMEOUT))?;
        let _ = stream.set_nodelay(true);
        let (ws, _) = tungstenite::client(url, stream).map_err(|e| anyhow!("websocket handshake: {e}"))?;
        let mut c = Self { ws, next_id: 0, asked: None, broken: false, changed: true, dirty_scenes: true, dirty_inputs: true, dirty_outputs: true };

        let hello = c.expect(0)?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": EVENTS });
        if let Some(auth) = hello.get("authentication") {
            let password = settings.password.as_deref().filter(|p| !p.is_empty()).context("OBS asks for a password; set it in Settings › OBS")?;
            let (Some(salt), Some(challenge)) = (auth["salt"].as_str(), auth["challenge"].as_str()) else {
                bail!("OBS sent a malformed authentication request");
            };
            identify["authentication"] = auth_response(password, salt, challenge).into();
        }
        c.send(json!({ "op": 1, "d": identify }))?;
        c.expect(2)?;
        if let Some(v) = hello["obsStudioVersion"].as_str().or(hello["obsWebSocketVersion"].as_str()) {
            with_state(|st| st.info.version = Some(v.to_owned()));
        }
        c.ws.get_mut().set_read_timeout(Some(POLL))?;
        Ok(c)
    }

    /// Read until a message with opcode `op` arrives, during the handshake.
    fn expect(&mut self, op: u64) -> Result<Value> {
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(m) = self.recv()?
                && m["op"].as_u64() == Some(op)
            {
                return Ok(m["d"].clone());
            }
        }
        bail!("no answer from OBS")
    }

    /// The initial state: version, scenes, inputs and outputs.
    fn load(&mut self) -> Result<()> {
        if let Ok(v) = self.request("GetVersion", Value::Null) {
            let version = v["obsVersion"].as_str().map(str::to_owned);
            with_state(|st| {
                st.info.version = version;
                st.info.connected = true;
                st.info.error = None;
            });
        }
        self.refresh()
    }

    fn send(&mut self, v: Value) -> Result<()> {
        self.ws.send(Message::text(v.to_string())).map_err(|e| {
            self.broken = true;
            anyhow!("sending to OBS: {e}")
        })
    }

    /// One message, or `None` when nothing arrived within the read timeout.
    fn recv(&mut self) -> Result<Option<Value>> {
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str(t.as_str()).ok()),
            Ok(Message::Close(f)) => {
                self.broken = true;
                let e = close_reason(f.as_ref());
                with_state(|st| st.info.error = Some(e.clone()));
                bail!("{e}")
            }
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(e) => {
                self.broken = true;
                Err(anyhow!("connection to OBS lost: {e}"))
            }
        }
    }

    /// Send a request and wait for its response, handling events that arrive meanwhile.
    fn request(&mut self, kind: &str, data: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        let mut d = json!({ "requestType": kind, "requestId": id });
        if !data.is_null() {
            d["requestData"] = data;
        }
        self.send(json!({ "op": 6, "d": d }))?;
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        while Instant::now() < deadline {
            let Some(m) = self.recv()? else { continue };
            match m["op"].as_u64() {
                Some(7) if m["d"]["requestId"].as_str() == Some(id.as_str()) => {
                    let status = &m["d"]["requestStatus"];
                    if status["result"].as_bool() == Some(true) {
                        return Ok(m["d"]["responseData"].clone());
                    }
                    let comment = status["comment"].as_str().unwrap_or("failed");
                    bail!("{kind}: {comment} (code {})", status["code"]);
                }
                Some(5) => self.event(&m["d"]),
                _ => {}
            }
        }
        bail!("{kind}: no answer from OBS")
    }

    /// Handle the events that arrived, then reload what they made stale.
    fn pump(&mut self) -> Result<()> {
        while let Some(m) = self.recv()? {
            if m["op"].as_u64() == Some(5) {
                self.event(&m["d"]);
            }
        }
        self.refresh()
    }

    fn event(&mut self, d: &Value) {
        let data = &d["eventData"];
        let name = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
        let active = data["outputActive"].as_bool().unwrap_or(false);
        match d["eventType"].as_str().unwrap_or_default() {
            "CurrentProgramSceneChanged" => {
                let scene = name("sceneName");
                if self.asked.as_ref().is_some_and(|(s, _)| *s == scene) {
                    self.asked = None;
                }
                with_state(|st| st.info.scene = Some(scene));
            }
            "SceneListChanged" | "SceneCreated" | "SceneRemoved" | "SceneNameChanged" => self.dirty_scenes = true,
            // Another scene collection: other scenes and inputs.
            "CurrentSceneCollectionChanged" => {
                self.dirty_scenes = true;
                self.dirty_inputs = true;
            }
            "InputCreated" | "InputRemoved" | "InputNameChanged" => self.dirty_inputs = true,
            "InputMuteStateChanged" => {
                let (input, muted) = (name("inputName"), data["inputMuted"].as_bool().unwrap_or(false));
                with_state(|st| st.muted.insert(input, muted));
            }
            "RecordStateChanged" | "StreamStateChanged" => self.dirty_outputs = true,
            "ReplayBufferStateChanged" => with_state(|st| st.replay = active),
            "VirtualcamStateChanged" => with_state(|st| st.virtualcam = active),
            "ExitStarted" => {
                self.broken = true;
                with_state(|st| st.info.error = Some("OBS was closed".into()));
            }
            _ => return,
        }
        self.changed = true;
    }

    fn refresh(&mut self) -> Result<()> {
        if std::mem::take(&mut self.dirty_scenes) {
            let r = self.request("GetSceneList", Value::Null)?;
            let mut scenes: Vec<(i64, String)> = r["scenes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| Some((s["sceneIndex"].as_i64().unwrap_or(0), s["sceneName"].as_str()?.to_owned())))
                .collect();
            // sceneIndex 0 is the bottom of OBS's list.
            scenes.sort_by_key(|(i, _)| std::cmp::Reverse(*i));
            let current = r["currentProgramSceneName"].as_str().map(str::to_owned);
            with_state(|st| {
                st.info.scenes = scenes.into_iter().map(|(_, n)| n).collect();
                st.info.scene = current;
            });
            self.changed = true;
        }
        if std::mem::take(&mut self.dirty_inputs) {
            let r = self.request("GetInputList", Value::Null)?;
            let names: Vec<String> =
                r["inputs"].as_array().into_iter().flatten().filter_map(|i| i["inputName"].as_str().map(str::to_owned)).collect();
            // Inputs without audio have no mute state.
            let mut audio = Vec::new();
            let mut muted = HashMap::new();
            for n in names {
                if let Ok(m) = self.request("GetInputMute", json!({ "inputName": n })) {
                    muted.insert(n.clone(), m["inputMuted"].as_bool().unwrap_or(false));
                    audio.push(n);
                }
                if self.broken {
                    bail!("connection to OBS lost");
                }
            }
            with_state(|st| {
                st.info.inputs = audio;
                st.muted = muted;
            });
            self.changed = true;
        }
        if std::mem::take(&mut self.dirty_outputs) {
            let rec = self.request("GetRecordStatus", Value::Null)?;
            let stream = self.request("GetStreamStatus", Value::Null)?;
            // Fail when the replay buffer is off in OBS's settings, or there is no virtual camera.
            let replay = self.request("GetReplayBufferStatus", Value::Null).ok();
            let vcam = self.request("GetVirtualCamStatus", Value::Null).ok();
            let on = |v: &Value| v["outputActive"].as_bool().unwrap_or(false);
            let ms = |v: &Value| v["outputDuration"].as_u64().unwrap_or(0);
            with_state(|st| {
                st.record.set(on(&rec), rec["outputPaused"].as_bool().unwrap_or(false), ms(&rec));
                st.stream.set(on(&stream), false, ms(&stream));
                st.replay = replay.as_ref().is_some_and(on);
                st.virtualcam = vcam.as_ref().is_some_and(on);
            });
            self.changed = true;
        }
        Ok(())
    }

    fn run(&mut self, action: &ObsAction, value: Option<u8>) -> Result<()> {
        let switch = |s: ObsSwitch, toggle: &'static str, start: &'static str, stop: &'static str| match s {
            ObsSwitch::Toggle => toggle,
            ObsSwitch::Start => start,
            ObsSwitch::Stop => stop,
        };
        let (kind, data) = match action {
            ObsAction::Scene(s) => {
                self.request("SetCurrentProgramScene", json!({ "sceneName": s }))?;
                self.asked = Some((s.clone(), Instant::now()));
                return Ok(());
            }
            // The thread adds these up and sends them through `step_scenes`.
            ObsAction::Scenes(dir) => return self.step_scenes(if dir == "prev" { -1 } else { 1 }),
            ObsAction::Record(r) => {
                let kind = match r {
                    ObsRecord::Toggle => "ToggleRecord",
                    ObsRecord::Start => "StartRecord",
                    ObsRecord::Stop => "StopRecord",
                    ObsRecord::Pause => "ToggleRecordPause",
                };
                (kind, Value::Null)
            }
            ObsAction::Stream(s) => (switch(*s, "ToggleStream", "StartStream", "StopStream"), Value::Null),
            ObsAction::Virtualcam(s) => (switch(*s, "ToggleVirtualCam", "StartVirtualCam", "StopVirtualCam"), Value::Null),
            ObsAction::Replay(r) => {
                let kind = match r {
                    ObsReplay::Toggle => "ToggleReplayBuffer",
                    ObsReplay::Start => "StartReplayBuffer",
                    ObsReplay::Stop => "StopReplayBuffer",
                    ObsReplay::Save => "SaveReplayBuffer",
                };
                (kind, Value::Null)
            }
            ObsAction::Mute(m) => match m.state {
                Mute::Toggle => ("ToggleInputMute", json!({ "inputName": m.input })),
                state => ("SetInputMute", json!({ "inputName": m.input, "inputMuted": state == Mute::On })),
            },
            ObsAction::Volume(v) => {
                let change = VolumeChange::parse(&v.level, value).with_context(|| format!("bad level {:?}", v.level))?;
                let current = match change {
                    VolumeChange::By(_) => {
                        let r = self.request("GetInputVolume", json!({ "inputName": v.input }))?;
                        db_to_fader(r["inputVolumeDb"].as_f64().unwrap_or(-100.0) as f32)
                    }
                    VolumeChange::To(_) => 0.0,
                };
                ("SetInputVolume", json!({ "inputName": v.input, "inputVolumeDb": fader_to_db(change.apply(current)) }))
            }
            ObsAction::Source(s) => {
                let scene = match &s.scene {
                    Some(scene) => scene.clone(),
                    None => self.request("GetCurrentProgramScene", Value::Null)?["currentProgramSceneName"]
                        .as_str()
                        .context("no program scene")?
                        .to_owned(),
                };
                let id = self.request("GetSceneItemId", json!({ "sceneName": scene, "sourceName": s.name }))?["sceneItemId"].clone();
                let enabled = match s.state {
                    Mute::On => true,
                    Mute::Off => false,
                    Mute::Toggle => {
                        let r = self.request("GetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id }))?;
                        !r["sceneItemEnabled"].as_bool().unwrap_or(false)
                    }
                };
                ("SetSceneItemEnabled", json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": enabled }))
            }
            ObsAction::Hotkey(h) => ("TriggerHotkeyByName", json!({ "hotkeyName": h })),
        };
        self.request(kind, data).map(drop)
    }
}

impl Conn {
    /// Move the program scene `by` places in OBS's list (negative: up), from the scene last
    /// asked for if OBS has not caught up with it yet.
    fn step_scenes(&mut self, by: i64) -> Result<()> {
        let (scenes, live) = with_state(|st| (st.info.scenes.clone(), st.info.scene.clone()));
        let asked = self.asked.as_ref().filter(|(_, t)| t.elapsed() < ASKED_FRESH).map(|(s, _)| s.clone());
        let base = asked.filter(|s| scenes.contains(s)).or(live);
        let Some(scene) = step(&scenes, base.as_deref(), by).cloned() else { bail!("OBS has no scenes") };
        if base.as_deref() == Some(scene.as_str()) {
            return Ok(()); // a whole number of laps
        }
        self.request("SetCurrentProgramScene", json!({ "sceneName": scene }))?;
        self.asked = Some((scene, Instant::now()));
        Ok(())
    }
}

/// The scene `by` places after `current` in the list (negative: before), wrapping around.
fn step<'a>(scenes: &'a [String], current: Option<&str>, by: i64) -> Option<&'a String> {
    let n = scenes.len() as i64;
    if n == 0 {
        return None;
    }
    let i = match current.and_then(|c| scenes.iter().position(|s| s == c)) {
        Some(i) => (i as i64 + by).rem_euclid(n),
        None => 0,
    };
    scenes.get(i as usize)
}

/// obs-websocket's authentication string.
fn auth_response(password: &str, salt: &str, challenge: &str) -> String {
    let secret = BASE64.encode(Sha256::digest(format!("{password}{salt}")));
    BASE64.encode(Sha256::digest(format!("{secret}{challenge}")))
}

fn close_reason(f: Option<&CloseFrame>) -> String {
    let Some(f) = f else { return "OBS closed the connection".into() };
    match u16::from(f.code) {
        4009 => "wrong OBS WebSocket password".into(),
        4010 => "OBS's WebSocket server is too old (needs OBS 28 or newer)".into(),
        code if f.reason.is_empty() => format!("OBS closed the connection (code {code})"),
        code => format!("OBS closed the connection: {} (code {code})", f.reason),
    }
}

// OBS's mixer slider position (0..=1) and dB, as its logarithmic fader maps them
// (`log_def_to_db` / `log_db_to_def` in libobs), so "50%" here is half-way on that slider.
const LOG_OFFSET_DB: f32 = 6.0;
const LOG_RANGE_DB: f32 = 96.0;

fn fader_to_db(def: f32) -> f32 {
    if def >= 1.0 {
        0.0
    } else if def <= 0.0 {
        -100.0
    } else {
        -(LOG_RANGE_DB + LOG_OFFSET_DB) * ((LOG_RANGE_DB + LOG_OFFSET_DB) / LOG_OFFSET_DB).powf(-def) + LOG_OFFSET_DB
    }
}

fn db_to_fader(db: f32) -> f32 {
    if db >= 0.0 {
        1.0
    } else if db <= -LOG_RANGE_DB {
        0.0
    } else {
        let (offset, range) = (LOG_OFFSET_DB.log10(), (LOG_RANGE_DB + LOG_OFFSET_DB).log10());
        ((-(-db + LOG_OFFSET_DB).log10()) + range) / (range - offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use masterhub_core::config::ObsVolume;

    #[test]
    fn auth_matches_the_protocol_example() {
        // obs-websocket's docs/generated/protocol.md, "Creating an authentication string".
        let r = auth_response("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=");
        assert_eq!(r, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn fader_round_trips() {
        for def in [0.05, 0.25, 0.5, 0.75, 0.99] {
            assert!((db_to_fader(fader_to_db(def)) - def).abs() < 1e-4, "{def}");
        }
        assert_eq!(fader_to_db(1.0), 0.0);
        assert_eq!(fader_to_db(0.0), -100.0);
        assert!((fader_to_db(0.5) + 18.74).abs() < 0.05);
    }

    #[test]
    fn steps_wrap() {
        let s: Vec<String> = ["A", "B", "C"].map(String::from).into();
        assert_eq!(step(&s, Some("C"), 1).unwrap(), "A");
        assert_eq!(step(&s, Some("A"), -1).unwrap(), "C");
        assert_eq!(step(&s, Some("A"), 5).unwrap(), "C");
        assert_eq!(step(&s, Some("B"), -7).unwrap(), "A");
        assert_eq!(step(&s, None, 1).unwrap(), "A");
        assert!(step(&[], None, 1).is_none());
    }

    #[test]
    fn fader_drags_coalesce() {
        let vol = |input: &str, level: &str| ObsAction::Volume(ObsVolume { input: input.into(), level: level.into() });
        let mut a = vec![(vol("Mic", "{value}"), Some(1)), (vol("Desk", "{value}"), Some(5)), (vol("Mic", "{value}"), Some(2)), (vol("Mic", "+2"), None)];
        coalesce(&mut a);
        assert_eq!(a.iter().map(|(_, v)| *v).collect::<Vec<_>>(), [Some(5), Some(2), None]);
    }

    #[test]
    fn clock_format() {
        assert_eq!(clock(Duration::from_secs(65)), "1:05");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }
}
