//! `masterhubd mcp`: a Model Context Protocol server for AI agents (see `docs/MCP.md`).
//!
//! The agent starts this process and speaks JSON-RPC 2.0 with it over stdin/stdout, one message
//! per line. Every tool is a request to the running service over the local IPC socket, so this
//! process holds no state and never opens a module. It refuses to start, and refuses each tool
//! call, unless the config has `[app] mcp = true` (Settings › AI agents in the app).

pub(crate) mod ask;
mod tools;

pub(crate) use ask::claim_priority;

use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use masterhub_core::ipc::Request;
use serde_json::{Value, json};

/// Protocol revisions this server speaks; the newest is offered to clients that ask for another.
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "OpenMasterHUB drives a Cooler Master MasterHUB: a keypad of 15 keys \
(index 0..=14, 5 columns × 3 rows, row-major from the top-left), a dial with a round screen, \
knobs (0 bottom-left, 1 bottom-right, 2 top), faders (0..=4, top first) and rollers (left, \
right). The config has profiles (each with keypad pages and folders, a dial, knobs, faders and \
rollers; a profile can inherit controls it does not set from a `base` profile) and setups \
(follow: the profile follows the focused app; manual: the user steps through profiles; hybrid: \
follow until a profile is pinned). Start with get_hub and list_profiles. Every edit is validated \
like the app's and saved to the user's config at once; the hub and the app pick it up live. \
Prefer the structured tools (set_key, set_dial, put_setup, ...) over put_config. When you need \
the user to pick from a short fixed set of options (2 to 5), call ask: it shows them on the \
user's keys (and as a form in your client, if it shows forms) and waits for an answer.";

/// The running service, or a stand-in in tests.
pub trait Hub {
    fn session_source(&self) -> Option<String>;
    fn call(&self, request: Request) -> Result<Value>;
    /// Ask on the keys and wait for a press (the `ask` tool).
    fn ask(&self, ask: &ask::Ask) -> Result<ask::Answer>;
}

/// The service over its local socket, one connection per request.
struct Service {
    calls: Arc<Mutex<Calls>>,
}

/// What the stdin reader shares with the main loop: the request being answered, the requests
/// the agent cancelled, whether it went away, and the answer to our own elicitation request.
#[derive(Default)]
struct Calls {
    current: Option<String>,
    /// The current request's `_meta.progressToken`, if the client wants progress.
    progress: Option<Value>,
    cancelled: std::collections::HashSet<String>,
    closed: bool,
    /// From `initialize`: the protocol revision, and whether the client shows forms.
    protocol: &'static str,
    elicitation: bool,
    /// The id of our pending `elicitation/create` (as JSON text), and the client's reply.
    awaiting: Option<String>,
    reply: Option<Value>,
}

impl Calls {
    fn current_cancelled(&self) -> bool {
        self.current.as_ref().is_some_and(|id| self.cancelled.contains(id))
    }
}

/// Our own requests to the client have string ids with this prefix.
const OWN_ID: &str = "openmasterhub-";

impl Service {
    /// Hold stdout only for one message so the reader can answer pings during an ask.
    fn send(&self, msg: &Value) {
        let mut out = std::io::stdout().lock();
        let mut line = serde_json::to_vec(msg).unwrap_or_default();
        line.push(b'\n');
        let _ = out.write_all(&line).and_then(|()| out.flush());
    }

    /// Ask the client to show the same question as a form, if it can; the request's id.
    fn elicit(&self, a: &ask::Ask) -> Option<String> {
        let (protocol, form) = {
            let c = self.calls.lock().unwrap();
            (c.protocol, c.elicitation)
        };
        if !form {
            return None;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = json!(format!("{OWN_ID}ask-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut params = json!({
            "message": a.question,
            "requestedSchema": {
                "type": "object",
                "properties": { "choice": { "type": "string", "title": "Answer", "enum": a.choices.iter().map(|c| &c.0).collect::<Vec<_>>() } },
                "required": ["choice"],
            },
        });
        if protocol >= "2025-11-25" {
            params["mode"] = json!("form");
        }
        let key = id.to_string();
        {
            let mut c = self.calls.lock().unwrap();
            c.awaiting = Some(key.clone());
            c.reply = None;
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params }));
        Some(key)
    }
}

/// The client's reply to the ask's form: a choice, or "answer in the chat" (declined). `None`
/// when it closed the form or failed: the question stays on the keys.
fn elicited(reply: &Value, a: &ask::Ask) -> Option<ask::Answer> {
    if let Some(e) = reply.get("error") {
        log::info!("ask: the client's form failed: {e}");
        return None;
    }
    match reply.pointer("/result/action").and_then(Value::as_str) {
        Some("accept") => {
            let choice = reply.pointer("/result/content/choice").and_then(Value::as_str)?;
            a.choices.iter().find(|c| c.0 == choice).map(|c| ask::Answer::Chose(c.0.clone()))
        }
        Some("decline") => Some(ask::Answer::Dismissed),
        _ => None,
    }
}

impl Hub for Service {
    fn session_source(&self) -> Option<String> {
        crate::claude::own_session_source()
    }

    fn call(&self, request: Request) -> Result<Value> {
        masterhub_core::ipc::call_once(request)
    }

    /// On the keys and, if the client shows forms, in the client too: the first answer wins and
    /// the other is withdrawn.
    fn ask(&self, a: &ask::Ask) -> Result<ask::Answer> {
        let form = self.elicit(a);
        let pending = std::cell::Cell::new(form.is_some());
        let poll = || {
            let mut c = self.calls.lock().unwrap();
            if c.current_cancelled() || c.closed {
                return Some(ask::Answer::Cancelled);
            }
            let reply = c.reply.take()?;
            pending.set(false);
            c.awaiting = None;
            elicited(&reply, a)
        };
        let sent = std::cell::Cell::new(0u64);
        // Progress lets clients that restart their timeout on it keep waiting.
        let waiting = || {
            let Some(token) = self.calls.lock().unwrap().progress.clone() else { return };
            sent.set(sent.get() + 1);
            self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/progress",
                "params": { "progressToken": token, "progress": sent.get(), "message": "Waiting for an answer" } }));
        };
        let answer = match ask::run(a, &poll, &waiting) {
            // No keys (the service is down): the form alone.
            Err(e) if pending.get() => {
                log::warn!("ask: {e:#}; asking in the client only");
                let mut tick = std::time::Instant::now() + ask::TICK;
                loop {
                    if let Some(answer) = poll() {
                        break Ok(answer);
                    }
                    if !pending.get() {
                        break Ok(ask::Answer::Unavailable);
                    }
                    if std::time::Instant::now() >= tick {
                        waiting();
                        tick += ask::TICK;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            Err(e) => {
                log::warn!("ask: {e:#}; no client form available");
                Ok(ask::Answer::Unavailable)
            }
            r => r,
        };
        if let Some(id) = form.filter(|_| pending.get()) {
            // Answered on the keys (or cancelled): take the form back.
            self.calls.lock().unwrap().awaiting = None;
            let id: Value = serde_json::from_str(&id).unwrap_or_default();
            self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/cancelled",
                "params": { "requestId": id, "reason": "answered on the MasterHUB" } }));
        }
        answer
    }
}

/// The protocol revision to answer an `initialize` asking for `asked` with.
fn negotiate(asked: &str) -> &'static str {
    PROTOCOL_VERSIONS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOL_VERSIONS[0])
}

/// Serve on stdin/stdout until the agent closes stdin.
pub fn run() -> Result<()> {
    let calls = Arc::new(Mutex::new(Calls { protocol: PROTOCOL_VERSIONS[0], ..Default::default() }));
    let hub = Service { calls: calls.clone() };
    // Refuse to start when off, so the agent's MCP list shows the server as failed and why.
    check_enabled(&hub)?;
    // Read on a thread, so a cancellation, the agent quitting or the reply to our own request
    // reaches an `ask` that waits.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader = calls.clone();
    let responder = Service { calls: calls.clone() };
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(msg) = serde_json::from_str::<Value>(&line) {
                let method = msg.get("method").and_then(Value::as_str);
                if method == Some("ping") {
                    if let Some(id) = msg.get("id") {
                        responder.send(&reply(id.clone(), json!({})));
                    }
                    continue;
                }
                if method == Some("notifications/cancelled")
                    && let Some(id) = msg.pointer("/params/requestId")
                {
                    reader.lock().unwrap().cancelled.insert(id.to_string());
                }
                if method.is_none()
                    && let Some(id) = msg.get("id")
                {
                    // A reply to our own request: keep it if it is still wanted.
                    let mut c = reader.lock().unwrap();
                    if c.awaiting.as_deref() == Some(&id.to_string()) {
                        c.reply = Some(msg);
                    }
                    continue;
                }
                if method == Some("initialize") {
                    let mut c = reader.lock().unwrap();
                    c.protocol = negotiate(msg.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or_default());
                    // A client that shows only URL forms says so with `url` alone.
                    c.elicitation = msg.pointer("/params/capabilities/elicitation").is_some_and(|e| {
                        e.as_object().is_some_and(|o| o.contains_key("form") || !o.contains_key("url"))
                    });
                }
            }
            if tx.send(line).is_err() {
                break;
            }
        }
        reader.lock().unwrap().closed = true;
    });
    for line in rx {
        if line.trim().is_empty() {
            continue;
        }
        let msg = serde_json::from_str::<Value>(&line).ok();
        {
            let mut c = calls.lock().unwrap();
            c.current = msg.as_ref().and_then(|m| Some(m.get("id")?.to_string()));
            c.progress = msg.as_ref().and_then(|m| m.pointer("/params/_meta/progressToken").cloned());
        }
        let reply = handle_line(&hub, &line);
        let cancelled = {
            let mut c = calls.lock().unwrap();
            let cancelled = c.current_cancelled();
            if let Some(id) = c.current.take() {
                c.cancelled.remove(&id);
            }
            cancelled
        };
        // MCP: a cancelled request gets no response.
        if let Some(reply) = reply.filter(|_| !cancelled) {
            let mut text = serde_json::to_vec(&reply)?;
            text.push(b'\n');
            let mut out = std::io::stdout().lock();
            out.write_all(&text)?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Whether a config's text turns the MCP server on (`[app] mcp = true`).
fn enabled(text: &str) -> bool {
    toml::from_str::<toml::Table>(text).ok().and_then(|t| t.get("app")?.get("mcp")?.as_bool()).unwrap_or(false)
}

fn check_enabled(hub: &dyn Hub) -> Result<()> {
    let text = hub.call(Request::GetConfig).context("asking the masterhubd service for its config")?;
    if !enabled(text.as_str().unwrap_or_default()) {
        bail!("the OpenMasterHUB MCP server is off; turn on Settings › AI agents › Run MCP server in the OpenMasterHUB app");
    }
    Ok(())
}

/// Answer one JSON-RPC line; `None` for notifications and responses, which get no reply.
fn handle_line(hub: &dyn Hub, line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    let method = msg.get("method").and_then(Value::as_str)?;
    let id = msg.get("id").cloned()?;
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    Some(match method {
        "initialize" => reply(id, initialize(&params)),
        "ping" => reply(id, json!({})),
        "tools/list" => reply(id, json!({ "tools": tools::list() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            if !tools::exists(name) {
                return Some(error(id, -32602, &format!("unknown tool {name:?}")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            reply(id, call_tool(hub, name, &args))
        }
        "resources/list" => reply(id, json!({ "resources": [] })),
        "prompts/list" => reply(id, json!({ "prompts": [] })),
        _ => error(id, -32601, &format!("method {method:?} not found")),
    })
}

fn initialize(params: &Value) -> Value {
    let version = negotiate(params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default());
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "openmasterhub", "title": "OpenMasterHUB", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// A tool's result, or its error as a result the agent reads (`isError`).
fn call_tool(hub: &dyn Hub, name: &str, args: &Value) -> Value {
    match check_enabled(hub).and_then(|()| tools::call(hub, name, args)) {
        Ok(v) => {
            let text = match v {
                Value::String(s) => s,
                v => serde_json::to_string_pretty(&v).unwrap_or_default(),
            };
            json!({ "content": [{ "type": "text", "text": text }] })
        }
        Err(e) => json!({ "content": [{ "type": "text", "text": format!("{e:#}") }], "isError": true }),
    }
}

fn reply(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use masterhub_core::config::Config;
    use masterhub_core::ipc::{HubState, ModuleState};

    use super::*;

    /// A service that keeps a config in memory and validates saves as the real one does.
    pub struct FakeHub {
        pub text: Mutex<String>,
        pub state: Mutex<HubState>,
        pub sent: Mutex<Vec<Request>>,
        pub source: Option<String>,
        pub sessions: Mutex<Vec<masterhub_core::ipc::SessionInfo>>,
    }

    impl FakeHub {
        pub fn new(text: &str) -> Self {
            Self {
                text: Mutex::new(text.to_owned()),
                state: Mutex::default(),
                sent: Mutex::default(),
                source: None,
                sessions: Mutex::default(),
            }
        }
        pub fn config(&self) -> Config {
            Config::parse(&self.text.lock().unwrap(), std::path::Path::new("/cfg")).unwrap()
        }
    }

    impl Hub for FakeHub {
        fn session_source(&self) -> Option<String> {
            self.source.clone()
        }

        fn call(&self, request: Request) -> Result<Value> {
            self.sent.lock().unwrap().push(request.clone());
            Ok(match request {
                Request::GetConfig => json!(*self.text.lock().unwrap()),
                Request::GetConfigPath => json!("/cfg/config.toml"),
                Request::SetConfig { toml } => {
                    let config = Config::parse_unchecked(&toml, std::path::Path::new("/cfg"))?;
                    crate::actions::validate_config(&config)?;
                    *self.text.lock().unwrap() = toml;
                    Value::Null
                }
                Request::GetState => serde_json::to_value(&*self.state.lock().unwrap())?,
                Request::GetModules => serde_json::to_value(vec![ModuleState {
                    kind: "keypad".into(),
                    serial: "SERIAL-NOT-SHOWN".into(),
                    base: None,
                    rotation: None,
                    key_turn: None,
                    socket: Some("22".into()),
                    placement: None,
                    firmware: Some("1.0".into()),
                    needs_replug: false,
                    firmware_update: None,
                }])?,
                Request::GetCapabilities => json!(["setups", "pin", "session_note"]),
                Request::GetSessions => serde_json::to_value(&*self.sessions.lock().unwrap())?,
                Request::GetOpenApps => json!(["firefox", "obs"]),
                Request::SetSetup { name } if name == "Nope" => bail!("no setup {name:?}"),
                _ => Value::Null,
            })
        }
        fn ask(&self, a: &ask::Ask) -> Result<ask::Answer> {
            Ok(ask::Answer::Chose(a.choices[0].0.clone()))
        }
    }

    pub const ON: &str = "[app]\nmcp = true\n\n[[profile]]\nname = \"Desktop\"\n\n[[profile.page]]\nname = \"Main\"\n";

    fn known(hub: &FakeHub) {
        hub.sessions.lock().unwrap().push(masterhub_core::ipc::SessionInfo {
            slot: 0,
            source: "example:s1".into(),
            name: "openmasterhub".into(),
            status: masterhub_core::ipc::Status::Working,
            since: 0,
            detail: Default::default(),
            note: None,
        });
    }

    #[test]
    fn set_status_reaches_the_agents_own_session() {
        use masterhub_core::ipc::SessionNote;
        let alone = FakeHub::new(ON);
        assert_eq!(call_tool(&alone, "set_status", &json!({"text": "x"}))["isError"], true);

        let hub = FakeHub { source: Some("example:s1".into()), ..FakeHub::new(ON) };
        // Not listed by the service yet: say so rather than show nothing.
        let unknown = call_tool(&hub, "set_status", &json!({"text": "Fixing"}));
        assert!(unknown["content"][0]["text"].as_str().unwrap().contains("does not know this session"));
        known(&hub);
        let r = call_tool(&hub, "set_status", &json!({"text": " Migrating tables ", "done": 3, "total": 5}));
        assert_eq!(r.get("isError"), None, "{r}");
        let note = SessionNote { text: "Migrating tables".into(), done: Some(3), total: Some(5) };
        assert!(hub.sent.lock().unwrap().contains(&Request::SetNote { source: "example:s1".into(), note: Some(note) }));
        call_tool(&hub, "set_status", &json!({"text": null}));
        assert_eq!(hub.sent.lock().unwrap().last(), Some(&Request::SetNote { source: "example:s1".into(), note: None }));
        for bad in [
            json!({}),
            json!({"text": "x", "done": 3, "total": 1}),
            json!({"text": " "}),
            json!({"text": "x".repeat(161)}),
            json!({"text": "one\ntwo"}),
            json!({"text": "x", "done": 1}),
            json!({"text": "x", "done": 1, "total": 0}),
            json!({"text": "x", "done": -1, "total": 2}),
        ] {
            assert_eq!(call_tool(&hub, "set_status", &bad)["isError"], true, "{bad}");
        }
    }

    fn rpc(hub: &dyn Hub, msg: Value) -> Option<Value> {
        handle_line(hub, &msg.to_string())
    }

    #[test]
    fn the_toggle_gates_every_call() {
        assert!(enabled(ON));
        assert!(!enabled(""));
        assert!(!enabled("[app]\nmcp = false\n"));
        assert!(!enabled("[app]\nmcp = \"yes\"\n"));
        let off = FakeHub::new("[[profile]]\nname = \"Desktop\"\n");
        assert!(check_enabled(&off).unwrap_err().to_string().contains("Run MCP server"));
        let r = rpc(&off, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_profiles"}})).unwrap();
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("off"));
        // Nothing but the gate's own read reached the service.
        assert!(off.sent.lock().unwrap().iter().all(|r| *r == Request::GetConfig));
    }

    #[test]
    fn protocol() {
        let hub = FakeHub::new(ON);
        let init = rpc(&hub, json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}})).unwrap();
        assert_eq!(init["id"], 0);
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        let newer = rpc(&hub, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2099-01-01"}})).unwrap();
        assert_eq!(newer["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert_eq!(rpc(&hub, json!({"jsonrpc":"2.0","method":"notifications/initialized"})), None);
        assert_eq!(rpc(&hub, json!({"jsonrpc":"2.0","id":2,"method":"ping"})).unwrap()["result"], json!({}));
        assert_eq!(rpc(&hub, json!({"jsonrpc":"2.0","id":3,"method":"nope"})).unwrap()["error"]["code"], -32601);
        assert_eq!(handle_line(&hub, "{not json").unwrap()["error"]["code"], -32700);
        let unknown = rpc(&hub, json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"reboot"}})).unwrap();
        assert_eq!(unknown["error"]["code"], -32602);

        let list = rpc(&hub, json!({"jsonrpc":"2.0","id":5,"method":"tools/list"})).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object" && t["description"].as_str().is_some_and(|d| !d.is_empty())));
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), n, "tool names are unique");

        let call = rpc(&hub, json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"list_profiles","arguments":{}}})).unwrap();
        assert_eq!(call["result"].get("isError"), None);
        assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("Desktop"));
    }

    #[test]
    fn ask_checks_its_input() {
        let hub = FakeHub::new(ON);
        let ask = |args: Value| call_tool(&hub, "ask", &args);
        let ok = ask(json!({"question": "Ship it?", "choices": ["Yes", {"label": "No", "color": "#cf222e"}]}));
        assert_eq!(ok.get("isError"), None);
        assert!(ok["content"][0]["text"].as_str().unwrap().contains("\"Yes\""));
        for bad in [
            json!({"question": "Q", "choices": []}),
            json!({"question": "Q", "choices": ["Same", " Same "]}),
            json!({"question": "x".repeat(301), "choices": ["Yes"]}),
            json!({"question": "Q", "choices": ["1", "2", "3", "4", "5", "6"]}),
            json!({"question": " ", "choices": ["A"]}),
            json!({"question": "Q", "choices": [""]}),
            json!({"question": "Q", "choices": [{"label": "A", "color": "red"}]}),
        ] {
            assert_eq!(ask(bad.clone())["isError"], true, "{bad}");
        }
    }

    #[test]
    fn form_replies() {
        let a = ask::Ask::new("Ship it?".into(), vec![("Yes".into(), None), ("No".into(), None)], None).unwrap();
        let reply = |result: Value| elicited(&json!({ "jsonrpc": "2.0", "id": "x", "result": result }), &a);
        assert_eq!(reply(json!({"action": "accept", "content": {"choice": "No"}})), Some(ask::Answer::Chose("No".into())));
        assert_eq!(reply(json!({"action": "decline"})), Some(ask::Answer::Dismissed));
        // Closed, unknown or failed: the question stays on the keys.
        assert_eq!(reply(json!({"action": "cancel"})), None);
        assert_eq!(reply(json!({"action": "accept", "content": {"choice": "Maybe"}})), None);
        assert_eq!(elicited(&json!({"id": "x", "error": {"code": -32601, "message": "no"}}), &a), None);
        assert_eq!(negotiate("2025-06-18"), "2025-06-18");
        assert_eq!(negotiate("1999-01-01"), PROTOCOL_VERSIONS[0]);
    }
}
