//! Home Assistant over its websocket API: runs `homeassistant` actions and keeps the entity
//! states that `homeassistant` widgets and conditions show.
//!
//! One thread owns the connection. It connects while the config uses Home Assistant (or an
//! action or the app asks), retries with a backoff while Home Assistant is unreachable, and
//! follows `state_changed` events. Service calls are not waited for: their results are read
//! with the events, so a slow script never holds up the dial.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

use masterhub_core::config::{HaAction, HaLevel, HaSettings, VolumeChange};
use masterhub_core::ipc::{HaEntity, HaInfo};
use masterhub_core::render::LiveData;
use masterhub_proto::Rgb as Color;

use crate::controller::Msg;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the handshake and the first state list may take (large installs send megabytes).
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a read waits for Home Assistant while the thread also watches for actions.
const POLL: Duration = Duration::from_millis(15);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A ping after this long without a message, and the connection counts as lost when nothing
/// arrives for twice as long.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// Limit each read batch even when events arrive faster than the socket timeout.
const EVENT_BATCH: usize = 64;
/// A cover's last asked-for position counts for this long after a step, even before Home
/// Assistant reports the cover moving.
const TARGET_FRESH: Duration = Duration::from_secs(3);
/// Service calls whose result has not arrived by then are forgotten.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// A light that is on and reports no colour, a switch, an open cover, ...
const WARM: Color = Color::new(220, 150, 20);
const RED: Color = Color::new(200, 30, 30);

enum Cmd {
    Run(HaAction, Option<u8>),
    /// The `[homeassistant]` settings, whether the config uses Home Assistant, and the entities
    /// its widgets and conditions show.
    Configure(HaSettings, bool, Vec<String>),
    /// Someone looked (the app's `get_homeassistant`): try to connect now if not connected.
    Poke,
}

struct Handle {
    tx: Sender<Cmd>,
    state: Mutex<State>,
}

static HA: OnceLock<Handle> = OnceLock::new();

#[derive(Default)]
struct State {
    connected: bool,
    error: Option<String>,
    version: Option<String>,
    entities: HashMap<String, Entity>,
}

/// What the widgets need of an entity's state.
#[derive(Debug, Clone, Default, PartialEq)]
struct Entity {
    state: String,
    name: Option<String>,
    unit: Option<String>,
    /// A light's colour.
    rgb: Option<Color>,
    /// A light's brightness, 0..=255.
    brightness: Option<u8>,
    /// A media player's volume, 0..=1.
    volume: Option<f64>,
    /// A cover's position, 0 (closed) ..= 100 (open).
    position: Option<u8>,
}

impl Entity {
    fn from_state(s: &Value) -> Self {
        let a = &s["attributes"];
        let rgb = a["rgb_color"].as_array().filter(|c| c.len() == 3).map(|c| {
            let ch = |i: usize| c[i].as_u64().unwrap_or(0).min(255) as u8;
            Color::new(ch(0), ch(1), ch(2))
        });
        Self {
            state: s["state"].as_str().unwrap_or_default().to_owned(),
            name: a["friendly_name"].as_str().map(str::to_owned),
            unit: a["unit_of_measurement"].as_str().filter(|u| !u.is_empty()).map(str::to_owned),
            rgb,
            brightness: a["brightness"].as_u64().map(|b| b.min(255) as u8),
            volume: a["volume_level"].as_f64(),
            position: a["current_position"].as_u64().map(|p| p.min(100) as u8),
        }
    }
}

/// Start the Home Assistant thread; `wake` gets [`Msg::HaChanged`] when a watched entity
/// changes or the connection comes or goes.
pub fn spawn(wake: Sender<Msg>) {
    let (tx, rx) = channel();
    if HA.set(Handle { tx, state: Mutex::new(State::default()) }).is_err() {
        return;
    }
    thread::Builder::new().name("homeassistant".into()).spawn(move || run(rx, wake)).expect("spawn homeassistant thread");
}

fn send(cmd: Cmd) {
    if let Some(h) = HA.get() {
        let _ = h.tx.send(cmd);
    }
}

/// Run an action; `value` is a fader position for `{value}`.
pub fn run_action(action: HaAction, value: Option<u8>) {
    if HA.get().is_none() {
        log::error!("homeassistant {action:?}: Home Assistant support is not running");
    }
    send(Cmd::Run(action, value));
}

/// Apply the `[homeassistant]` settings; `used`: connect and stay connected; `watched`: the
/// entities whose changes redraw widgets.
pub fn configure(settings: &HaSettings, used: bool, watched: Vec<String>) {
    send(Cmd::Configure(settings.clone(), used, watched));
}

/// The connection and every entity, for `get_homeassistant`.
pub fn info() -> HaInfo {
    send(Cmd::Poke);
    let Some(h) = HA.get() else { return HaInfo::default() };
    let s = h.state.lock().unwrap();
    let mut entities: Vec<HaEntity> =
        s.entities.iter().map(|(id, e)| HaEntity { id: id.clone(), name: e.name.clone(), state: e.state.clone() }).collect();
    entities.sort_by(|a, b| a.id.cmp(&b.id));
    HaInfo { connected: s.connected, error: s.error.clone(), version: s.version.clone(), entities }
}

/// What a `homeassistant` widget shows now.
pub fn live(entity: &str) -> LiveData {
    let lamp = |text: &str, caption: &str, lit: Option<Color>| LiveData::Lamp { text: text.to_owned(), caption: Some(caption.to_owned()), lit };
    let Some(h) = HA.get() else { return lamp("HA", "offline", None) };
    let s = h.state.lock().unwrap();
    if !s.connected {
        return lamp("HA", "offline", None);
    }
    let Some(e) = s.entities.get(entity) else { return lamp("?", entity, None) };
    let caption = e.name.as_deref().unwrap_or(entity);
    let domain = entity.split('.').next().unwrap_or_default();
    match e.state.as_str() {
        "unavailable" | "unknown" | "" => return lamp("N/A", caption, None),
        "triggered" => return lamp("Alarm", caption, Some(RED)),
        _ => {}
    }
    if e.state.parse::<f64>().is_ok() {
        return lamp(&number(&e.state, e.unit.as_deref()), caption, None);
    }
    if !is_on(&e.state) {
        return lamp(&words(&e.state), caption, None);
    }
    let text = match (domain, e.brightness, e.position) {
        ("light", Some(b), _) => format!("{}%", (b as u32 * 100 + 127) / 255),
        // Open, partly open or moving: how far open, live while it moves.
        ("cover", _, Some(p)) => format!("{p}%"),
        _ => words(&e.state),
    };
    lamp(&text, caption, Some(e.rgb.filter(|c| c.r as u16 + c.g as u16 + c.b as u16 > 60).unwrap_or(WARM)))
}

/// Whether `entity` is in `state` (case-insensitive), or without one, whether its widget
/// would light up.
pub fn holds(entity: &str, state: Option<&str>) -> bool {
    match state {
        Some(want) => {
            let Some(h) = HA.get() else { return false };
            let s = h.state.lock().unwrap();
            s.connected && s.entities.get(entity).is_some_and(|e| e.state.eq_ignore_ascii_case(want.trim()))
        }
        None => matches!(live(entity), LiveData::Lamp { lit: Some(_), .. }),
    }
}

/// States that light a widget up.
fn is_on(state: &str) -> bool {
    matches!(state, "on" | "open" | "opening" | "closing" | "playing" | "home" | "unlocked" | "unlocking" | "active" | "cleaning")
}

/// `"armed_away"` → `"Armed away"`.
fn words(state: &str) -> String {
    let s = state.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A sensor value with its unit, at most one decimal when it would be long.
fn number(state: &str, unit: Option<&str>) -> String {
    let v = match state.parse::<f64>() {
        Ok(n) if state.len() > 5 && n.fract() != 0.0 => format!("{n:.1}"),
        _ => state.to_owned(),
    };
    match unit {
        Some(u) if u.starts_with('°') || u == "%" => format!("{v}{u}"),
        Some(u) => format!("{v} {u}"),
        None => v,
    }
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let h = HA.get().expect("homeassistant state");
    f(&mut h.state.lock().unwrap())
}

// ───────────────────────────── thread ─────────────────────────────

fn run(rx: Receiver<Cmd>, wake: Sender<Msg>) {
    let mut settings = HaSettings::default();
    let mut used = false;
    let mut watched: HashSet<String> = HashSet::new();
    let mut conn: Option<Conn> = None;
    let mut next_try = Instant::now();
    let mut last_try: Option<Instant> = None;
    let mut backoff = Duration::from_secs(1);
    let mut last_error: Option<String> = None;
    let changed = |wake: &Sender<Msg>| {
        let _ = wake.send(Msg::HaChanged);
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
                Cmd::Configure(s, u, w) => {
                    if s != settings || (!u && conn.is_some()) {
                        if conn.take().is_some() {
                            log::info!("Home Assistant: disconnected (settings changed)");
                        }
                        with_state(|st| *st = State::default());
                        changed(&wake);
                        next_try = Instant::now();
                        backoff = Duration::from_secs(1);
                        last_error = None;
                    }
                    settings = s;
                    used = u;
                    let w: HashSet<String> = w.into_iter().collect();
                    if w != watched {
                        watched = w;
                        changed(&wake);
                    }
                }
                Cmd::Poke => poked = true,
                Cmd::Run(a, v) => actions.push((a, v)),
            }
        }
        coalesce(&mut actions);

        let now = Instant::now();
        let recent = last_try.is_some_and(|t| now.duration_since(t) < Duration::from_secs(2));
        if conn.is_none() && ((used && now >= next_try) || ((poked || !actions.is_empty()) && !recent)) {
            last_try = Some(now);
            match Conn::open(&settings) {
                Ok(c) => {
                    log::info!("Home Assistant: connected to {}", settings.ws_url());
                    last_error = None;
                    backoff = Duration::from_secs(1);
                    conn = Some(c);
                    changed(&wake);
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    // Retries fail the same way while Home Assistant is down: log each reason once.
                    if last_error.as_deref() != Some(msg.as_str()) {
                        log::info!("Home Assistant: {msg}");
                        last_error = Some(msg.clone());
                    }
                    with_state(|st| *st = State { error: Some(msg), ..State::default() });
                    next_try = now + backoff;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }

        let Some(c) = conn.as_mut() else {
            for (a, _) in actions {
                let why = with_state(|st| st.error.clone()).unwrap_or_else(|| "not connected".into());
                log::error!("homeassistant {a:?}: Home Assistant at {}: {why}", settings.ws_url());
            }
            continue;
        };
        for (a, v) in actions {
            if let Err(e) = c.run(&a, v) {
                log::error!("homeassistant {a:?}: {e:#}");
            }
            if c.broken {
                break;
            }
        }
        if !c.broken
            && let Err(e) = c.pump(&watched)
        {
            log::warn!("Home Assistant: {e:#}");
        }
        if c.changed {
            c.changed = false;
            changed(&wake);
        }
        if c.broken {
            conn = None;
            let error = with_state(|st| {
                let e = st.error.take();
                *st = State { error: e.clone(), ..State::default() };
                e
            });
            log::info!("Home Assistant: disconnected{}", error.map(|e| format!(" ({e})")).unwrap_or_default());
            changed(&wake);
            next_try = Instant::now() + backoff;
        }
    }
}

/// Keep only the newest `{value}` action per entity: fader drags send many.
fn coalesce(actions: &mut Vec<(HaAction, Option<u8>)>) {
    let follows = |a: &HaAction| match a {
        HaAction::Brightness(l) | HaAction::Volume(l) | HaAction::Position(l) if l.level.contains("{value}") => Some((std::mem::discriminant(a), l.entity.clone())),
        _ => None,
    };
    let mut i = 0;
    while i < actions.len() {
        let key = follows(&actions[i].0);
        if key.is_some() && actions[i + 1..].iter().any(|(b, _)| follows(b) == key) {
            actions.remove(i);
        } else {
            i += 1;
        }
    }
}

// ───────────────────────────── connection ─────────────────────────────

struct VolumeTarget {
    level: f64,
    request: u64,
    at: Instant,
}

struct Conn {
    /// Optimistic steps are separate from the last reported volume.
    volumes: HashMap<String, VolumeTarget>,
    ws: WebSocket<TcpStream>,
    next_id: u64,
    /// The `state_changed` subscription.
    events_id: u64,
    /// Service calls sent and not answered yet: what they were, for the log.
    pending: HashMap<u64, (String, Instant)>,
    last_heard: Instant,
    pinged: bool,
    /// The cover positions last asked for, and when: a fast turn steps on from there, since
    /// a slow cover still reports where it is, not where it is going.
    targets: HashMap<String, (u8, Instant)>,
    /// The socket failed or Home Assistant closed it.
    broken: bool,
    /// A watched entity changed since the controller was last told.
    changed: bool,
}

impl Conn {
    /// Connect, authenticate, subscribe to state changes and load every state.
    fn open(settings: &HaSettings) -> Result<Self> {
        let url = settings.ws_url();
        let uri: tungstenite::http::Uri = url.parse().with_context(|| format!("{url:?} is not an address"))?;
        match uri.scheme_str() {
            Some("ws") => {}
            Some("wss") => bail!("https:// (wss://) is not supported yet; use Home Assistant's local http:// address"),
            _ => bail!("{url:?}: expected http://host:8123"),
        }
        let token = settings.token.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let token = token.context("no access token; create a long-lived one in Home Assistant (Profile → Security) and set it in Settings › Home Assistant")?;
        let host = uri.host().context("no host in the Home Assistant address")?;
        let port = uri.port_u16().unwrap_or(8123);
        let addr = (host, port).to_socket_addrs().with_context(|| format!("cannot resolve {host}"))?.next().with_context(|| format!("cannot resolve {host}"))?;
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| match e.kind() {
            ErrorKind::ConnectionRefused => anyhow!("nothing answers at {host}:{port}; is Home Assistant running?"),
            ErrorKind::TimedOut | ErrorKind::WouldBlock => anyhow!("no answer from {host}:{port}"),
            _ => anyhow!("connecting to {addr}: {e}"),
        })?;
        stream.set_read_timeout(Some(LOAD_TIMEOUT))?;
        let _ = stream.set_nodelay(true);
        let (ws, _) = tungstenite::client(url.as_str(), stream).map_err(|e| anyhow!("websocket handshake: {e}"))?;
        let mut c = Self {
            ws,
            volumes: HashMap::new(),
            next_id: 0,
            events_id: 0,
            pending: HashMap::new(),
            last_heard: Instant::now(),
            pinged: false,
            targets: HashMap::new(),
            broken: false,
            changed: true,
        };

        let hello = c.expect(&["auth_required", "auth_ok"])?;
        let mut version = hello["ha_version"].as_str().map(str::to_owned);
        if hello["type"] == "auth_required" {
            c.send(json!({ "type": "auth", "access_token": token }))?;
            let r = c.expect(&["auth_ok", "auth_invalid"])?;
            if r["type"] == "auth_invalid" {
                let why = r["message"].as_str().unwrap_or("invalid access token");
                bail!("the access token was refused ({why})");
            }
            version = r["ha_version"].as_str().map(str::to_owned).or(version);
        }

        c.events_id = c.next_id + 1;
        let mut updates = HashMap::new();
        c.command(json!({ "type": "subscribe_events", "event_type": "state_changed" }), &mut updates)?;
        let states = c.command(json!({ "type": "get_states" }), &mut updates)?;
        let mut entities: HashMap<String, Entity> = states
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((s["entity_id"].as_str()?.to_owned(), Entity::from_state(s))))
            .collect();
        // A change can arrive while the snapshot is in flight, including an entity removal.
        for (id, fresh) in updates {
            apply_update(&mut entities, id, fresh);
        }
        log::debug!("Home Assistant: {} entities", entities.len());
        with_state(|st| *st = State { connected: true, error: None, version, entities });
        c.ws.get_mut().set_read_timeout(Some(POLL))?;
        Ok(c)
    }

    /// Read until a message of one of these types arrives, during the handshake.
    fn expect(&mut self, types: &[&str]) -> Result<Value> {
        let deadline = Instant::now() + LOAD_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(m) = self.recv()?
                && types.iter().any(|t| m["type"] == *t)
            {
                return Ok(m);
            }
        }
        bail!("no answer from Home Assistant (is this its address?)")
    }

    /// Send a command and wait for its result, during the handshake.
    fn command(&mut self, mut msg: Value, updates: &mut HashMap<String, Option<Entity>>) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        msg["id"] = id.into();
        let kind = msg["type"].as_str().unwrap_or_default().to_owned();
        self.send(msg)?;
        let deadline = Instant::now() + LOAD_TIMEOUT;
        while Instant::now() < deadline {
            let Some(m) = self.recv()? else { continue };
            if let Some((entity, fresh)) = self.event(&m) {
                updates.insert(entity.to_owned(), fresh);
            }
            if m["type"] == "result" && m["id"].as_u64() == Some(id) {
                if m["success"].as_bool() == Some(true) {
                    return Ok(m["result"].clone());
                }
                bail!("{kind}: {}", error_text(&m["error"]));
            }
        }
        bail!("{kind}: no answer from Home Assistant")
    }

    fn send(&mut self, v: Value) -> Result<()> {
        self.ws.send(Message::text(v.to_string())).map_err(|e| {
            self.broken = true;
            anyhow!("sending to Home Assistant: {e}")
        })
    }

    /// One message, or `None` when nothing arrived within the read timeout.
    fn recv(&mut self) -> Result<Option<Value>> {
        match self.ws.read() {
            Ok(Message::Text(t)) => {
                self.last_heard = Instant::now();
                self.pinged = false;
                Ok(serde_json::from_str(t.as_str()).ok())
            }
            Ok(Message::Close(f)) => {
                self.broken = true;
                let e = close_reason(f.as_ref());
                with_state(|st| st.error = Some(e.clone()));
                bail!("{e}")
            }
            Ok(_) => {
                self.last_heard = Instant::now();
                Ok(None)
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(e) => {
                self.broken = true;
                with_state(|st| st.error = Some("the connection was lost".into()));
                Err(anyhow!("connection lost: {e}"))
            }
        }
    }

    /// Handle what arrived: state changes and service call results; keep the connection alive.
    fn pump(&mut self, watched: &HashSet<String>) -> Result<()> {
        let until = Instant::now() + POLL;
        for _ in 0..EVENT_BATCH {
            let Some(m) = self.recv()? else { break };
            self.message(&m, watched);
            if Instant::now() >= until {
                break;
            }
        }
        let quiet = self.last_heard.elapsed();
        if quiet >= KEEPALIVE * 2 {
            self.broken = true;
            with_state(|st| st.error = Some("no answer to a ping".into()));
            bail!("no answer to a ping");
        }
        if quiet >= KEEPALIVE && !self.pinged {
            self.pinged = true;
            self.next_id += 1;
            let id = self.next_id;
            self.send(json!({ "id": id, "type": "ping" }))?;
        }
        self.volumes.retain(|_, v| v.at.elapsed() < TARGET_FRESH);
        self.pending.retain(|_, (what, at)| {
            let alive = at.elapsed() < CALL_TIMEOUT;
            if !alive {
                log::warn!("homeassistant {what}: no result from Home Assistant");
            }
            alive
        });
        Ok(())
    }

    fn event<'a>(&self, m: &'a Value) -> Option<(&'a str, Option<Entity>)> {
        if m["type"] != "event" || m["id"].as_u64() != Some(self.events_id) {
            return None;
        }
        let data = &m["event"]["data"];
        let new = &data["new_state"];
        Some((data["entity_id"].as_str()?, (!new.is_null()).then(|| Entity::from_state(new))))
    }

    fn message(&mut self, m: &Value, watched: &HashSet<String>) {
        if let Some((entity, fresh)) = self.event(m) {
            if let Some(target) = self.volumes.get(entity)
                && fresh.as_ref().is_none_or(|e| e.volume == Some(target.level))
            {
                self.volumes.remove(entity);
            }
            let differs = with_state(|st| apply_update(&mut st.entities, entity.to_owned(), fresh));
            if differs && watched.contains(entity) {
                self.changed = true;
            }
        } else if m["type"] == "result"
            && let Some(id) = m["id"].as_u64()
            && let Some((what, _)) = self.pending.remove(&id)
            && m["success"].as_bool() != Some(true)
        {
            self.volumes.retain(|_, v| v.request != id);
            log::error!("homeassistant {what}: {}", error_text(&m["error"]));
        }
    }

    /// Call a service without waiting for its result.
    fn call(&mut self, service: &str, entity: Option<&str>, data: Map<String, Value>) -> Result<()> {
        let (domain, name) = service.split_once('.').with_context(|| format!("{service:?} is not domain.service"))?;
        self.next_id += 1;
        let id = self.next_id;
        let mut msg = json!({ "id": id, "type": "call_service", "domain": domain, "service": name, "service_data": data });
        if let Some(e) = entity {
            msg["target"] = json!({ "entity_id": e });
        }
        self.send(msg)?;
        let what = match entity {
            Some(e) => format!("{service} {e}"),
            None => service.to_owned(),
        };
        self.pending.insert(id, (what, Instant::now()));
        Ok(())
    }

    fn run(&mut self, action: &HaAction, value: Option<u8>) -> Result<()> {
        let level = |l: &HaLevel| VolumeChange::parse(&l.level, value).with_context(|| format!("bad level {:?}", l.level));
        match action {
            HaAction::Toggle(e) => self.call("homeassistant.toggle", Some(e), Map::new()),
            HaAction::TurnOn(e) => self.call("homeassistant.turn_on", Some(e), Map::new()),
            HaAction::TurnOff(e) => self.call("homeassistant.turn_off", Some(e), Map::new()),
            HaAction::Brightness(l) => {
                let data = match level(l)? {
                    VolumeChange::By(d) => json!({ "brightness_step_pct": d }),
                    VolumeChange::To(v) => json!({ "brightness_pct": v }),
                };
                self.call("light.turn_on", Some(&l.entity), object(data))
            }
            HaAction::Volume(l) => {
                let change = level(l)?;
                let current = self.volumes.get(&l.entity)
                    .filter(|v| v.at.elapsed() < TARGET_FRESH)
                    .map(|v| v.level)
                    .or_else(|| with_state(|st| st.entities.get(&l.entity).and_then(|e| e.volume)));
                let target = match (change, current) {
                    (VolumeChange::To(_), _) => change.apply(0.0),
                    (VolumeChange::By(_), Some(c)) => change.apply(c as f32),
                    // The player does not report its volume: let it step on its own.
                    (VolumeChange::By(d), None) => {
                        let service = if d < 0 { "media_player.volume_down" } else { "media_player.volume_up" };
                        return self.call(service, Some(&l.entity), Map::new());
                    }
                };
                let target = (target as f64 * 100.0).round() / 100.0;
                self.call("media_player.volume_set", Some(&l.entity), object(json!({ "volume_level": target })))?;
                self.volumes.insert(l.entity.clone(), VolumeTarget { level: target, request: self.next_id, at: Instant::now() });
                Ok(())
            }
            HaAction::Position(l) => {
                let change = level(l)?;
                let (current, moving) = with_state(|st| {
                    let e = st.entities.get(&l.entity);
                    (e.and_then(|e| e.position), e.is_some_and(|e| matches!(e.state.as_str(), "opening" | "closing")))
                });
                // The last target while the cover still heads there, else where it reports to be.
                let asked = self.targets.get(&l.entity).filter(|(_, at)| moving || at.elapsed() < TARGET_FRESH).map(|(p, _)| *p);
                let target = match (change, asked.or(current)) {
                    (VolumeChange::To(_), _) => (change.apply(0.0) * 100.0).round() as u8,
                    (VolumeChange::By(_), Some(base)) => (change.apply(base as f32 / 100.0) * 100.0).round() as u8,
                    // The cover reports no position: open or close it all the way.
                    (VolumeChange::By(d), None) => {
                        let service = if d < 0 { "cover.close_cover" } else { "cover.open_cover" };
                        return self.call(service, Some(&l.entity), Map::new());
                    }
                };
                self.targets.insert(l.entity.clone(), (target, Instant::now()));
                self.call("cover.set_cover_position", Some(&l.entity), object(json!({ "position": target })))
            }
            HaAction::Stop(e) => {
                self.targets.remove(e);
                self.call("cover.stop_cover", Some(e), Map::new())
            }
            HaAction::Call(c) => self.call(&c.service, c.entity.as_deref(), c.data.clone().unwrap_or_default()),
        }
    }
}

fn apply_update(entities: &mut HashMap<String, Entity>, id: String, fresh: Option<Entity>) -> bool {
    match fresh {
        Some(e) => entities.insert(id, e.clone()).as_ref() != Some(&e),
        None => entities.remove(&id).is_some(),
    }
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

fn error_text(e: &Value) -> String {
    let message = e["message"].as_str().unwrap_or("failed");
    match e["code"].as_str() {
        Some(code) => format!("{message} ({code})"),
        None => message.to_owned(),
    }
}

fn close_reason(f: Option<&CloseFrame>) -> String {
    match f {
        Some(f) if !f.reason.is_empty() => format!("the connection was closed: {}", f.reason),
        _ => "the connection was closed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_snapshot_and_busy_connection() {
        use std::net::TcpListener;

        let (tx, _rx) = channel();
        assert!(HA.set(Handle { tx, state: Mutex::new(State::default()) }).is_ok());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = HaSettings { url: Some(format!("ws://{}", listener.local_addr().unwrap())), token: Some("test".into()) };
        let server = thread::spawn(move || {
            let accept = || {
                let (stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(LOAD_TIMEOUT)).unwrap();
                tungstenite::accept(stream).unwrap()
            };
            let send = |ws: &mut WebSocket<TcpStream>, msg: Value| ws.send(Message::text(msg.to_string())).unwrap();
            let read = |ws: &mut WebSocket<TcpStream>| -> Value { serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap() };
            for success in [false, true] {
                let mut ws = accept();
                send(&mut ws, json!({"type":"auth_ok"}));
                let sub = read(&mut ws);
                assert_eq!(sub["type"], "subscribe_events");
                send(&mut ws, json!({"type":"result", "id":sub["id"], "success":success, "error":{"message":"denied"}}));
                if !success {
                    continue;
                }
                let snapshot = read(&mut ws);
                assert_eq!(snapshot["type"], "get_states");
                let event = json!({"type":"event", "id":sub["id"], "event":{"data":{"entity_id":"light.desk","new_state":{"state":"on"}}}});
                send(&mut ws, event.clone());
                send(&mut ws, json!({"type":"result", "id":snapshot["id"], "success":true, "result":[
                    {"entity_id":"light.desk","state":"off"},
                    {"entity_id":"media_player.tv","state":"playing","attributes":{"volume_level":0.3}}
                ]}));
                let first = read(&mut ws);
                assert_eq!(first["service_data"]["volume_level"], 0.4);
                for _ in 0..=EVENT_BATCH {
                    send(&mut ws, event.clone());
                }
                send(&mut ws, json!({"type":"result", "id":first["id"], "success":false}));
                let retry = read(&mut ws);
                assert_eq!(retry["service_data"]["volume_level"], 0.4);
            }
        });

        assert!(Conn::open(&settings).err().unwrap().to_string().contains("denied"));
        assert!(!with_state(|s| s.connected));
        let mut conn = Conn::open(&settings).unwrap();
        assert!(holds("light.desk", Some("on")));
        let step = HaAction::Volume(level("media_player.tv", "+10"));
        conn.run(&step, None).unwrap();
        let watched = HashSet::new();
        conn.pump(&watched).unwrap();
        // The failure is behind a full batch. The controller gets a turn before we read it.
        assert!(!conn.pending.is_empty());
        let deadline = Instant::now() + LOAD_TIMEOUT;
        while !conn.pending.is_empty() {
            assert!(Instant::now() < deadline);
            conn.pump(&watched).unwrap();
        }
        conn.run(&step, None).unwrap();
        server.join().unwrap();
    }

    fn level(entity: &str, level: &str) -> HaLevel {
        HaLevel { entity: entity.into(), level: level.into() }
    }

    #[test]
    fn coalesces_fader_moves_per_entity() {
        let mut a = vec![
            (HaAction::Brightness(level("light.a", "{value}")), Some(10)),
            (HaAction::Brightness(level("light.b", "{value}")), Some(20)),
            (HaAction::Toggle("light.a".into()), None),
            (HaAction::Brightness(level("light.a", "{value}")), Some(30)),
            (HaAction::Volume(level("light.a", "{value}")), Some(40)),
            (HaAction::Position(level("cover.a", "{value}")), Some(1)),
            (HaAction::Position(level("cover.a", "{value}")), Some(2)),
            (HaAction::Brightness(level("light.a", "+5")), None),
            (HaAction::Brightness(level("light.a", "+5")), None),
        ];
        coalesce(&mut a);
        let values: Vec<Option<u8>> = a.iter().map(|(_, v)| *v).collect();
        assert_eq!(values, [Some(20), None, Some(30), Some(40), Some(2), None, None]);
    }

    #[test]
    fn formats_states() {
        assert_eq!(words("armed_away"), "Armed away");
        assert_eq!(words("off"), "Off");
        assert_eq!(number("21.5", Some("°C")), "21.5°C");
        assert_eq!(number("21.5678", Some("°C")), "21.6°C");
        assert_eq!(number("1234", Some("W")), "1234 W");
        assert_eq!(number("55", Some("%")), "55%");
        assert!(is_on("on") && is_on("playing") && !is_on("off") && !is_on("closed"));
    }

    #[test]
    fn reads_entity_attributes() {
        let s = json!({ "entity_id": "light.desk", "state": "on", "attributes": { "friendly_name": "Desk", "brightness": 128, "rgb_color": [255, 100, 0] } });
        let e = Entity::from_state(&s);
        assert_eq!(e.name.as_deref(), Some("Desk"));
        assert_eq!(e.brightness, Some(128));
        assert_eq!(e.rgb, Some(Color::new(255, 100, 0)));
        assert_eq!(e.volume, None);
    }
}
