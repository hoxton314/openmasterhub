//! hox-commander (hoxc): its sessions on keys and the dial, its prompts on the keypad, its usage
//! limits and machines, and actions on its sessions (`docs/HOXC.md`).
//!
//! One thread owns the connection to the hub. It connects while the config uses hoxc, logs in by
//! Tailscale identity, follows `/api/events` (a reader thread per stream) and reloads
//! `/api/state` when the stream cannot resume. Actions run on threads of their own, so a slow
//! hub never holds up the controller. A second thread shows waiting prompts on the keypad and
//! the dial (see [`popup`]).

mod api;
pub mod model;
mod popup;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use masterhub_core::config::{HoxcBucket, HoxcSettings, SessionSort, Widget};
use masterhub_core::render::LiveData;
use masterhub_core::ipc::{HoxcInfo, HoxcName};
use masterhub_proto::Rgb as Color;
use serde_json::{Value, json};

use crate::controller::Msg;
use api::{Api, Token, Unauthorized};
use model::Hub;

const MIN_BACKOFF: Duration = Duration::from_secs(2);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// What the controller and the popup need besides the hub's data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub font: Option<PathBuf>,
    /// The `[status] attention` colour: the popup's dial ring.
    pub attention: Option<Color>,
    pub sort: SessionSort,
}

enum Input {
    Configure(HoxcSettings, bool, Style),
    /// An event of stream `generation`.
    Event(u64, api::Event),
    /// Stream `generation` ended, with why.
    Ended(u64, String),
    /// A call was refused: log in again.
    Relogin,
    /// Someone looked (the app): connect now if not connected.
    Poke,
}

#[derive(Default)]
struct Shared {
    connected: bool,
    error: Option<String>,
    url: Option<String>,
    device: Option<String>,
    hub: Hub,
    settings: HoxcSettings,
    used: bool,
    style: Style,
    /// For actions: the hub and a current login.
    api: Option<(Api, String)>,
    /// Prompts dismissed from the keypad (request ids), not shown again until `review`.
    snoozed: HashSet<String>,
}

struct Handle {
    tx: Sender<Input>,
    state: Mutex<Shared>,
    /// A `HoxcChanged` is on its way to the controller.
    dirty: AtomicBool,
    wake: Sender<Msg>,
    /// The stream in use; older reader threads stop at their next event.
    generation: AtomicU64,
}

static HOXC: OnceLock<Handle> = OnceLock::new();

/// Start the hoxc threads; `wake` gets [`Msg::HoxcChanged`] when anything shown changes.
pub fn spawn(wake: Sender<Msg>) {
    let (tx, rx) = channel();
    let handle = Handle { tx, state: Mutex::new(Shared::default()), dirty: AtomicBool::new(false), wake, generation: AtomicU64::new(0) };
    if HOXC.set(handle).is_err() {
        return;
    }
    thread::Builder::new().name("hoxc".into()).spawn(move || run(rx)).expect("spawn hoxc thread");
    thread::Builder::new().name("hoxc-popup".into()).spawn(popup::run).expect("spawn hoxc popup thread");
}

fn handle() -> Option<&'static Handle> {
    HOXC.get()
}

fn send(input: Input) {
    if let Some(h) = handle() {
        let _ = h.tx.send(input);
    }
}

fn shared<R>(f: impl FnOnce(&mut Shared) -> R) -> Option<R> {
    handle().map(|h| f(&mut h.state.lock().unwrap()))
}

/// Tell the controller once until it has looked.
fn changed() {
    if let Some(h) = handle()
        && !h.dirty.swap(true, Ordering::AcqRel)
    {
        let _ = h.wake.send(Msg::HoxcChanged);
    }
}

/// The controller has taken in the last change.
pub fn seen() {
    if let Some(h) = handle() {
        h.dirty.store(false, Ordering::Release);
    }
}

/// Apply the `[hoxc]` settings; `used`: connect and stay connected.
pub fn configure(settings: &HoxcSettings, used: bool, style: Style) {
    send(Input::Configure(settings.clone(), used, style));
}

/// Connected to the hub, with its state loaded.
pub fn connected() -> bool {
    shared(|s| s.connected).unwrap_or(false)
}

/// Read the hub's data while connected.
pub fn with<R>(f: impl FnOnce(&Hub, &Style) -> R) -> Option<R> {
    shared(|s| s.connected.then(|| f(&s.hub, &s.style))).flatten()
}

/// The connection and the names the editor offers, for `get_hoxc`.
pub fn info() -> HoxcInfo {
    send(Input::Poke);
    shared(|s| {
        let names = |mut v: Vec<HoxcName>| {
            v.sort_by_key(|a| a.name.to_lowercase());
            v
        };
        let hub = &s.hub;
        let on = s.connected;
        HoxcInfo {
            connected: on,
            url: s.url.clone(),
            error: s.error.clone(),
            device: s.device.clone(),
            active: if on { hub.sessions.values().filter(|x| x.live()).count() as u32 } else { 0 },
            attention: if on { hub.sessions.values().filter(|x| x.needs_you()).count() as u32 } else { 0 },
            machines: if on { names(hub.machines.values().map(|m| HoxcName { id: m.id.clone(), name: m.name.clone() }).collect()) } else { vec![] },
            projects: if on { names(hub.projects.values().map(|p| HoxcName { id: p.id.clone(), name: p.name.clone() }).collect()) } else { vec![] },
            accounts: if on { names(hub.accounts.values().map(|a| HoxcName { id: a.id.clone(), name: a.label.clone() }).collect()) } else { vec![] },
        }
    })
    .unwrap_or_default()
}

/// Show the prompts dismissed from the keypad again.
pub fn review() {
    shared(|s| s.snoozed.clear());
}

fn snooze(request: &str) {
    shared(|s| s.snoozed.insert(request.to_owned()));
}

fn set_error(e: Option<String>) {
    shared(|s| s.error = e);
}

/// What a `hoxc_usage` or `hoxc_machine` widget shows now.
pub fn live(w: &Widget) -> Option<LiveData> {
    let offline = || LiveData::Lamp { text: "hoxc".into(), caption: Some("offline".into()), lit: None };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    match w {
        Widget::HoxcUsage { account, bucket } => Some(with(|hub, _| usage_live(hub, account.as_deref(), *bucket, now)).unwrap_or_else(offline)),
        Widget::HoxcMachine { machine } => Some(with(|hub, _| machine_live(hub, machine)).unwrap_or_else(offline)),
        _ => None,
    }
}

fn usage_live(hub: &Hub, account: Option<&str>, bucket: HoxcBucket, now: i64) -> LiveData {
    let short = match bucket {
        HoxcBucket::FiveHour => "5h",
        HoxcBucket::SevenDay => "7d",
    };
    let Some((a, u)) = hub.usage(account, bucket) else {
        return LiveData::Text { text: "–".into(), caption: Some(account.map_or_else(|| short.to_owned(), |a| format!("{a} {short}"))) };
    };
    let left = u.resets_at.map(|t| t - now).filter(|l| *l > 0).map(|l| match l {
        l if l >= 86_400 => format!("{}d{}h", l / 86_400, l % 86_400 / 3600),
        l if l >= 3600 => format!("{}h{:02}", l / 3600, l % 3600 / 60),
        l => format!("{}m", (l + 59) / 60),
    });
    let who = if account.is_some() { format!("{} ", a.label) } else { String::new() };
    let caption = match left {
        Some(l) => format!("{who}{short} · {l}"),
        None => format!("{who}{short}"),
    };
    LiveData::Gauge { fraction: (u.used_pct / 100.0).clamp(0.0, 1.0), text: format!("{:.0}%", u.used_pct), caption }
}

fn machine_live(hub: &Hub, want: &str) -> LiveData {
    let Some(m) = hub.find_machine(want) else { return LiveData::Lamp { text: "?".into(), caption: Some(want.to_owned()), lit: None } };
    let (caption, lit) = match (m.online, m.waking) {
        (true, _) => ("online", Some(Color::new(40, 170, 90))),
        (false, true) => ("waking", Some(Color::new(220, 150, 20))),
        (false, false) => ("offline", None),
    };
    LiveData::Lamp { text: m.name.clone(), caption: Some(caption.into()), lit }
}

// ───────────────────────────── connection ─────────────────────────────

struct Conn {
    api: Api,
    token: Token,
    last_event: Option<String>,
    /// `/api/state` loaded on this connection.
    loaded: bool,
}

fn run(rx: Receiver<Input>) {
    let mut conn: Option<Conn> = None;
    let mut backoff = MIN_BACKOFF;
    let mut retry_at = Instant::now();
    loop {
        let (settings, used) = shared(|s| (s.settings.clone(), s.used)).unwrap_or_default();
        let url = used.then(|| api::hub_url(settings.url.as_deref())).flatten();
        if url.is_none() && (used || conn.is_some()) {
            if used && conn.is_none() {
                set_error(Some("no hub address: set [hoxc] url".into()));
            }
            disconnect(&mut conn);
        }
        if let Some(url) = url.as_deref()
            && conn.is_none()
            && Instant::now() >= retry_at
        {
            shared(|s| s.url = Some(url.to_owned()));
            match connect(url, settings.pin.as_deref()) {
                Ok(c) => {
                    log::info!("hoxc: connected to {url}");
                    backoff = MIN_BACKOFF;
                    conn = Some(c);
                }
                Err(e) => {
                    log::warn!("hoxc: {e:#}");
                    set_error(Some(format!("{e:#}")));
                    retry_at = Instant::now() + backoff;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }
        let wait = match &conn {
            Some(c) => c.token.renew_at.saturating_duration_since(Instant::now()),
            None if url.is_some() => retry_at.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait.max(Duration::from_millis(10))) {
            Ok(Input::Configure(settings, used, style)) => {
                let reconnect = shared(|s| {
                    let reconnect = s.settings.url != settings.url || s.settings.pin != settings.pin || s.used != used;
                    (s.settings, s.used, s.style) = (settings, used, style);
                    reconnect
                })
                .unwrap_or(false);
                if reconnect {
                    disconnect(&mut conn);
                    retry_at = Instant::now();
                    backoff = MIN_BACKOFF;
                }
                changed();
            }
            Ok(Input::Poke) => {
                if conn.is_none() {
                    retry_at = retry_at.min(Instant::now() + MIN_BACKOFF);
                }
            }
            Ok(Input::Event(generation, event)) => {
                let current = handle().is_some_and(|h| h.generation.load(Ordering::Acquire) == generation);
                if let (true, Some(c)) = (current, conn.as_mut())
                    && let Err(e) = on_event(c, event)
                {
                    log::warn!("hoxc: {e:#}");
                    lost(&mut conn, &e, &mut retry_at);
                }
            }
            Ok(Input::Ended(generation, why)) => {
                if handle().is_some_and(|h| h.generation.load(Ordering::Acquire) == generation) && conn.is_some() {
                    log::info!("hoxc: event stream ended ({why}), reconnecting");
                    // Resume from the last event on a fresh stream.
                    if let Some(Err(e)) = conn.as_mut().map(stream) {
                        lost(&mut conn, &e, &mut retry_at);
                    }
                }
            }
            Ok(Input::Relogin) => {
                if let Some(c) = conn.as_mut() {
                    c.token.renew_at = Instant::now();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Renew the login before it runs out; a refused renewal logs in again.
        if let Some(c) = conn.as_mut()
            && Instant::now() >= c.token.renew_at
        {
            let fresh = c.api.refresh(&c.token.jwt).or_else(|_| c.api.login(settings.pin.as_deref()));
            match fresh {
                Ok(t) => {
                    c.token = t;
                    let api = c.api.clone();
                    let jwt = c.token.jwt.clone();
                    shared(|s| s.api = Some((api, jwt)));
                }
                Err(e) => lost(&mut conn, &e, &mut retry_at),
            }
        }
    }
}

/// Log in and start following events; the state loads on the stream's first event.
fn connect(url: &str, pin: Option<&str>) -> Result<Conn> {
    let api = Api::new(url);
    let token = api.login(pin)?;
    shared(|s| {
        s.device = token.device.clone();
        s.api = Some((api.clone(), token.jwt.clone()));
    });
    let mut c = Conn { api, token, last_event: None, loaded: false };
    stream(&mut c)?;
    Ok(c)
}

fn client_id() -> String {
    let host = std::env::var("HOSTNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok()).unwrap_or_default();
    let host: String = host.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    if host.is_empty() { "openmasterhub".into() } else { format!("openmasterhub-{host}") }
}

/// Open `/api/events` (resuming after the last event) and read it on a thread of its own.
fn stream(c: &mut Conn) -> Result<()> {
    let Some(h) = handle() else { return Err(anyhow!("hoxc is not running")) };
    let mut events = c.api.events(&c.token.jwt, c.last_event.as_deref(), &client_id())?;
    let generation = h.generation.fetch_add(1, Ordering::AcqRel) + 1;
    let tx = h.tx.clone();
    thread::Builder::new()
        .name("hoxc-events".into())
        .spawn(move || {
            loop {
                if handle().is_none_or(|h| h.generation.load(Ordering::Acquire) != generation) {
                    return;
                }
                match events.next() {
                    Ok(Some(e)) => {
                        if tx.send(Input::Event(generation, e)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => return drop(tx.send(Input::Ended(generation, "closed".into()))),
                    Err(e) => return drop(tx.send(Input::Ended(generation, format!("{e:#}")))),
                }
            }
        })
        .context("starting the event reader")?;
    Ok(())
}

fn on_event(c: &mut Conn, e: api::Event) -> Result<()> {
    if e.id.is_some() {
        c.last_event = e.id.clone();
    }
    match e.kind.as_str() {
        "connection" => {
            // A stream that cannot resume (or the first one) needs the whole state.
            if !c.loaded || e.data["resume"].as_str() != Some("ok") {
                let state = c.api.get(&c.token.jwt, "/api/state")?;
                let hub = Hub::from_state(&state);
                log::info!("hoxc: {} sessions, {} machines", hub.sessions.len(), hub.machines.len());
                shared(|s| {
                    s.hub = hub;
                    s.connected = true;
                    s.error = None;
                });
                c.loaded = true;
                changed();
            }
        }
        "heartbeat" => {}
        kind => {
            if shared(|s| s.hub.apply(kind, &e.data)).unwrap_or(false) {
                changed();
            }
        }
    }
    Ok(())
}

fn lost(conn: &mut Option<Conn>, e: &anyhow::Error, retry_at: &mut Instant) {
    log::warn!("hoxc: connection lost: {e:#}");
    set_error(Some(format!("{e:#}")));
    disconnect(conn);
    *retry_at = Instant::now() + MIN_BACKOFF;
}

fn disconnect(conn: &mut Option<Conn>) {
    if let Some(h) = handle() {
        h.generation.fetch_add(1, Ordering::AcqRel);
    }
    let was = conn.take().is_some() || connected();
    shared(|s| {
        s.connected = false;
        s.api = None;
        s.hub = Hub::default();
    });
    if was {
        changed();
    }
}

// ───────────────────────────── actions ─────────────────────────────

/// One request to the hub on behalf of a key.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Read { session: String, seq: i64 },
    Interrupt(String),
    Stop(String),
    Resume(String),
    Archive(String),
    /// Answer a prompt: allow or deny it, or pick `answer` (question, option) for a question.
    Decide { session: String, request: String, allow: bool, answer: Option<(String, String)> },
    Send { session: String, text: String },
    New { project: String, machine: Option<String>, agent: Option<String>, model: Option<String>, text: Option<String> },
    Wake(String),
    /// A session stopped at its usage limit: switch to `account` or wait.
    Limit { session: String, account: Option<String> },
}

impl Call {
    fn request(&self) -> (String, Value) {
        let at = |id: &str, what: &str| format!("/api/sessions/{}/{what}", enc(id));
        match self {
            Self::Read { session, seq } => (at(session, "read"), json!({ "seq": seq })),
            Self::Interrupt(s) => (at(s, "interrupt"), json!({})),
            Self::Stop(s) => (at(s, "stop"), json!({})),
            Self::Resume(s) => (at(s, "resume"), json!({})),
            Self::Archive(s) => (at(s, "archive"), json!({})),
            Self::Decide { session, request, allow, answer } => {
                let mut body = json!({ "decision": if *allow { "allow" } else { "deny" } });
                if let Some((q, a)) = answer {
                    body["answers"] = json!({ q.as_str(): a });
                }
                (format!("/api/sessions/{}/permissions/{}", enc(session), enc(request)), body)
            }
            Self::Send { session, text } => {
                (at(session, "messages"), json!({ "local_id": local_id(), "content": text, "delivery": "queue" }))
            }
            Self::New { project, machine, agent, model, text } => {
                let mut body = json!({ "project_id": project });
                for (k, v) in [("machine_id", machine), ("agent", agent), ("model", model), ("first_message", text)] {
                    if let Some(v) = v {
                        body[k] = json!(v);
                    }
                }
                ("/api/sessions".into(), body)
            }
            Self::Wake(m) => (format!("/api/machines/{}/wake", enc(m)), json!({})),
            Self::Limit { session, account: Some(a) } => (at(session, "limit-decision"), json!({ "action": "switch", "account_id": a })),
            Self::Limit { session, account: None } => (at(session, "limit-decision"), json!({ "action": "wait" })),
        }
    }
}

/// Path segments from the hub are ids, but never trust them to be URL-safe.
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn local_id() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("omh-{nanos:x}")
}

/// Calls and opened sessions, instead of the hub (tests).
#[cfg(test)]
pub static CALLS: Mutex<Vec<Result<Call, String>>> = Mutex::new(Vec::new());

/// Connected, with `hub` as the hub's state (tests).
#[cfg(test)]
pub fn install_for_test(hub: Hub) {
    let (wake, _) = channel();
    let (tx, _) = channel();
    let _ = HOXC.set(Handle { tx, state: Mutex::new(Shared::default()), dirty: AtomicBool::new(false), wake, generation: AtomicU64::new(0) });
    shared(|s| {
        (s.hub, s.connected, s.used) = (hub, true, true);
        s.settings.popup = Some(false);
    });
}

/// Send `call` to the hub on a thread of its own.
pub fn call(call: Call) {
    if cfg!(test) {
        #[cfg(test)]
        CALLS.lock().unwrap().push(Ok(call));
        return;
    }
    let Some((api, jwt)) = shared(|s| s.api.clone()).flatten() else {
        return log::warn!("hoxc {call:?}: not connected to the hub");
    };
    thread::spawn(move || {
        let (path, body) = call.request();
        log::info!("hoxc: POST {path}");
        if let Err(e) = api.post(&jwt, &path, body) {
            log::error!("hoxc {call:?}: {e:#}");
            if e.downcast_ref::<Unauthorized>().is_some() || e.chain().any(|c| c.downcast_ref::<Unauthorized>().is_some()) {
                send(Input::Relogin);
            }
        }
    });
}

/// Open session `id` in the hox-commander desktop app, or in the browser without it.
pub fn open(id: &str) {
    if cfg!(test) {
        #[cfg(test)]
        CALLS.lock().unwrap().push(Err(id.to_owned()));
        return;
    }
    let Some(base) = shared(|s| s.api.as_ref().map(|(a, _)| a.base().to_owned()).or_else(|| s.url.clone())).flatten() else {
        return log::warn!("hoxc open: no hub address");
    };
    let path = format!("/s/{}", enc(id));
    thread::spawn(move || {
        let desktop = std::env::var_os("HOXC_DESKTOP").unwrap_or_else(|| "hoxc-desktop".into());
        match std::process::Command::new(&desktop).args(["--open", &path]).spawn() {
            Ok(mut child) => {
                log::info!("hoxc: opening {path} in the desktop app");
                // A running app hands the path over and exits; a first launch keeps running.
                let _ = child.wait();
            }
            Err(_) => {
                let link = format!("{base}{path}");
                log::info!("hoxc: opening {link}");
                if let Err(e) = crate::claude::open_link(&link) {
                    log::error!("opening {link}: {e:#}");
                }
            }
        }
    });
}

/// The account to switch a limited session to: the first enabled Claude account other than
/// its own whose limits are not reached, by priority.
pub fn switch_target(hub: &Hub, current: &str) -> Option<String> {
    let mut v: Vec<&model::Account> = hub
        .accounts
        .values()
        .filter(|a| a.provider == "claude" && a.enabled && a.id != current)
        .filter(|a| a.usage.values().all(|u| u.status != "rejected" && u.used_pct < 100.0))
        .collect();
    v.sort_by_key(|a| (a.priority, a.label.clone()));
    v.first().map(|a| a.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_map_to_hub_requests() {
        let decide = Call::Decide { session: "s/1".into(), request: "r 1".into(), allow: true, answer: Some(("Which?".into(), "A".into())) };
        let (path, body) = decide.request();
        assert_eq!(path, "/api/sessions/s%2F1/permissions/r%201");
        assert_eq!(body, json!({ "decision": "allow", "answers": { "Which?": "A" } }));
        let deny = Call::Decide { session: "s".into(), request: "r".into(), allow: false, answer: None };
        assert_eq!(deny.request().1, json!({ "decision": "deny" }));
        let new = Call::New { project: "p".into(), machine: Some("m".into()), agent: None, model: None, text: Some("go".into()) };
        assert_eq!(new.request(), ("/api/sessions".into(), json!({ "project_id": "p", "machine_id": "m", "first_message": "go" })));
        assert_eq!(Call::Read { session: "s".into(), seq: 7 }.request(), ("/api/sessions/s/read".into(), json!({ "seq": 7 })));
        assert_eq!(Call::Limit { session: "s".into(), account: None }.request().1, json!({ "action": "wait" }));
        let (path, body) = Call::Send { session: "s".into(), text: "continue".into() }.request();
        assert_eq!((path.as_str(), &body["content"], &body["delivery"]), ("/api/sessions/s/messages", &json!("continue"), &json!("queue")));
    }

    #[test]
    fn usage_and_machines() {
        let hub = Hub::from_state(&json!({
            "machines": [{"id": "m", "name": "desk", "online": false, "waking": {"since": 1}}],
            "accounts": [{"id": "a", "label": "Pro", "provider": "claude", "usage": {"five_hour": {"used_pct": 42.6, "resets_at": 1000 + 7500}}}],
        }));
        let LiveData::Gauge { text, caption, fraction } = usage_live(&hub, None, HoxcBucket::FiveHour, 1000) else { panic!() };
        assert_eq!((text.as_str(), caption.as_str()), ("43%", "5h · 2h05"));
        assert!((fraction - 0.426).abs() < 1e-6);
        assert!(matches!(usage_live(&hub, Some("Pro"), HoxcBucket::SevenDay, 0), LiveData::Text { .. }));
        let LiveData::Lamp { text, caption, lit } = machine_live(&hub, "DESK") else { panic!() };
        assert_eq!((text.as_str(), caption.as_deref(), lit.is_some()), ("desk", Some("waking"), true));
        assert_eq!(switch_target(&hub, "x"), Some("a".into()));
        assert_eq!(switch_target(&hub, "a"), None);
    }
}

/// The real hub's state, read-only (live tests).
#[cfg(test)]
pub fn live_hub() -> Hub {
    let api = Api::new(&api::hub_url(None).expect("HOXC_HUB_URL or hox-commander's config"));
    let token = api.login(std::env::var("HOXC_PIN").ok().as_deref()).unwrap();
    Hub::from_state(&api.get(&token.jwt, "/api/state").unwrap())
}

/// Against a real hub, read-only: `HOXC_HUB_URL=https://… cargo test -p masterhubd hoxc_live -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore = "needs a hox-commander hub on the tailnet"]
    fn hoxc_live() {
        let url = api::hub_url(None).expect("HOXC_HUB_URL or hox-commander's config");
        let api = Api::new(&url);
        let token = api.login(std::env::var("HOXC_PIN").ok().as_deref()).unwrap();
        println!("logged in as {:?}", token.device);
        let hub = Hub::from_state(&api.get(&token.jwt, "/api/state").unwrap());
        let live = hub.sessions.values().filter(|s| s.live()).count();
        println!("{} sessions ({live} live), {} machines, {} projects, {} accounts", hub.sessions.len(), hub.machines.len(), hub.projects.len(), hub.accounts.len());
        for s in hub.list(&model::Filter::default(), SessionSort::Urgent).iter().take(5) {
            println!("  {:<12} {:<10} prompts {} context {:?}", s.badge(hub.machine_online(s)).label(), s.agent, s.pending.len(), s.context);
        }
        println!("usage 5h: {:?}", hub.usage(None, HoxcBucket::FiveHour).map(|(_, u)| u.used_pct));
        let mut events = api.events(&token.jwt, None, "openmasterhub-test").unwrap();
        let first = events.next().unwrap().unwrap();
        assert_eq!(first.kind, "connection");
        println!("stream: {} {}", first.kind, first.data);
        api.refresh(&token.jwt).unwrap();
    }
}
