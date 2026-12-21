//! hox-commander's hub over HTTPS: whois login, `/api/state`, the `/api/events` stream and the
//! session actions. The hub only answers on the tailnet and knows this machine by its Tailscale
//! identity, so a login needs no stored credential (a PIN only when the hub has one set).

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const CALL_TIMEOUT: Duration = Duration::from_secs(20);
/// The hub sends a heartbeat every 25 s; a stream silent for this long is gone.
const STREAM_SILENCE: Duration = Duration::from_secs(70);
/// `/api/state` carries every session's summary: megabytes with a long history.
const MAX_STATE: u64 = 64 * 1024 * 1024;
const MAX_LINE: usize = 8 * 1024 * 1024;

/// The hub refused the token: log in again.
#[derive(Debug)]
pub struct Unauthorized;

impl std::fmt::Display for Unauthorized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the hub refused the login")
    }
}

impl std::error::Error for Unauthorized {}

/// A login: the bearer token and when to renew it.
#[derive(Clone)]
pub struct Token {
    pub jwt: String,
    pub renew_at: Instant,
    /// The name the hub knows this machine by.
    pub device: Option<String>,
}

#[derive(Clone)]
pub struct Api {
    base: String,
    calls: ureq::Agent,
    stream: ureq::Agent,
}

fn agent(read: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(read))
        .timeout_send_request(Some(CALL_TIMEOUT))
        .user_agent(concat!("openmasterhub/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The hub's address: the config's, `HOXC_HUB_URL`, or the `hub_url` of hox-commander's desktop
/// or runner config on this machine (a runner's `wss://host/runner` gives `https://host`).
pub fn hub_url(configured: Option<&str>) -> Option<String> {
    let clean = |u: &str| Some(u.trim().trim_end_matches('/').to_owned()).filter(|u| !u.is_empty());
    if let Some(u) = configured.and_then(clean) {
        return Some(u);
    }
    if let Some(u) = std::env::var("HOXC_HUB_URL").ok().as_deref().and_then(clean) {
        return Some(u);
    }
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".config")))?
        .join("hoxc");
    let read = |file: &str| -> Option<String> {
        let text = std::fs::read_to_string(dir.join(file)).ok()?;
        let table: toml::Table = text.parse().ok()?;
        table.get("hub_url")?.as_str().map(str::to_owned)
    };
    if let Some(u) = read("desktop.toml").as_deref().and_then(clean) {
        return Some(u);
    }
    read("runner.toml").as_deref().and_then(runner_to_hub)
}

/// `wss://host/runner` → `https://host`.
fn runner_to_hub(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = match scheme {
        "wss" => "https",
        "ws" => "http",
        s => s,
    };
    let host = rest.split('/').next().filter(|h| !h.is_empty())?;
    Some(format!("{scheme}://{host}"))
}

impl Api {
    pub fn new(base: &str) -> Self {
        Self { base: base.trim_end_matches('/').to_owned(), calls: agent(CALL_TIMEOUT), stream: agent(STREAM_SILENCE) }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Log in by Tailscale identity (and `pin`, when the hub asks for one).
    pub fn login(&self, pin: Option<&str>) -> Result<Token> {
        let body = match pin.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => json!({ "pin": p }),
            None => json!({}),
        };
        let v = self.send("POST", "/api/auth", None, Some(body)).context("logging in to the hub")?;
        token(&v)
    }

    /// A fresh token before the old one runs out.
    pub fn refresh(&self, jwt: &str) -> Result<Token> {
        token(&self.send("POST", "/api/auth/refresh", Some(jwt), None)?)
    }

    pub fn get(&self, jwt: &str, path: &str) -> Result<Value> {
        self.send("GET", path, Some(jwt), None)
    }

    pub fn post(&self, jwt: &str, path: &str, body: Value) -> Result<Value> {
        self.send("POST", path, Some(jwt), Some(body))
    }

    fn send(&self, method: &str, path: &str, jwt: Option<&str>, body: Option<Value>) -> Result<Value> {
        let url = self.url(path);
        let auth = jwt.map(|j| format!("Bearer {j}"));
        let response = match method {
            "GET" => {
                let mut r = self.calls.get(&url);
                if let Some(a) = &auth {
                    r = r.header("Authorization", a);
                }
                r.call()
            }
            _ => {
                let mut r = self.calls.post(&url);
                if let Some(a) = &auth {
                    r = r.header("Authorization", a);
                }
                r.content_type("application/json").send(body.unwrap_or(Value::Null).to_string())
            }
        };
        let mut response = response.map_err(|e| anyhow!("{method} {path}: {e}"))?;
        let status = response.status().as_u16();
        let text = response.body_mut().with_config().limit(MAX_STATE).read_to_string().map_err(|e| anyhow!("{method} {path}: {e}"))?;
        if status == 401 {
            return Err(anyhow::Error::new(Unauthorized).context(format!("{method} {path}")));
        }
        if !(200..300).contains(&status) {
            let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let msg = v["error"]["msg"].as_str().or(v["error"]["code"].as_str()).map(str::to_owned).unwrap_or_else(|| format!("HTTP {status}"));
            bail!("{method} {path}: {msg}");
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).with_context(|| format!("{method} {path}: not JSON"))
    }

    /// Follow `/api/events`, from after `last` when given.
    pub fn events(&self, jwt: &str, last: Option<&str>, client_id: &str) -> Result<Events<Box<dyn Read + Send>>> {
        let mut r = self.stream.get(self.url("/api/events")).header("Authorization", format!("Bearer {jwt}")).header("Accept", "text/event-stream");
        r = r.query("client_id", client_id);
        if let Some(l) = last {
            r = r.query("last_event_id", l);
        }
        let response = r.call().map_err(|e| anyhow!("GET /api/events: {e}"))?;
        match response.status().as_u16() {
            200 => {}
            401 => return Err(anyhow::Error::new(Unauthorized).context("GET /api/events")),
            s => bail!("GET /api/events: HTTP {s}"),
        }
        let reader: Box<dyn Read + Send> = Box::new(response.into_body().into_reader());
        Ok(Events::new(reader))
    }
}

fn token(v: &Value) -> Result<Token> {
    let jwt = v["jwt"].as_str().filter(|j| !j.is_empty()).ok_or_else(|| anyhow!("the hub sent no token"))?.to_owned();
    let secs = v["expires_in"].as_u64().unwrap_or(3600);
    // Renew with a quarter of its life left.
    let renew_at = Instant::now() + Duration::from_secs(secs * 3 / 4);
    Ok(Token { jwt, renew_at, device: v["device"].as_str().map(str::to_owned) })
}

/// One server-sent event.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub id: Option<String>,
    pub kind: String,
    pub data: Value,
}

/// Server-sent events from a stream.
pub struct Events<R> {
    lines: BufReader<R>,
}

impl<R: Read> Events<R> {
    pub fn new(r: R) -> Self {
        Self { lines: BufReader::new(r) }
    }

    /// The next event; `None` when the stream ends.
    pub fn next(&mut self) -> Result<Option<Event>> {
        let (mut id, mut kind, mut data) = (None, String::new(), String::new());
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = (&mut self.lines).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf)?;
            if n == 0 {
                return Ok(None);
            }
            if buf.len() > MAX_LINE {
                bail!("an event line is too long");
            }
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if data.is_empty() && kind.is_empty() {
                    continue;
                }
                let data = if data.is_empty() { Value::Null } else { serde_json::from_str(&data).unwrap_or(Value::String(data)) };
                return Ok(Some(Event { id, kind: if kind.is_empty() { "message".into() } else { kind }, data }));
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "id" => id = Some(value.to_owned()),
                "event" => kind = value.to_owned(),
                "data" => {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(value);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_sent_events() {
        let text = ": hi\n\nevent: connection\ndata: {\"resume\":\"gap\"}\n\nid: e:2\nevent: session-updated\ndata: {\"id\":\r\ndata: \"s\"}\n\nevent: heartbeat\ndata: {}\n\npartial";
        let mut e = Events::new(text.as_bytes());
        let first = e.next().unwrap().unwrap();
        assert_eq!((first.kind.as_str(), first.id), ("connection", None));
        assert_eq!(first.data["resume"], "gap");
        let second = e.next().unwrap().unwrap();
        assert_eq!(second.id.as_deref(), Some("e:2"));
        assert_eq!(second.data["id"], "s", "data lines join with a newline");
        assert_eq!(e.next().unwrap().unwrap().kind, "heartbeat");
        assert_eq!(e.next().unwrap(), None, "an unterminated event is dropped at the end");
    }

    #[test]
    fn runner_url_gives_the_hub() {
        assert_eq!(runner_to_hub("wss://cmd.example/runner").as_deref(), Some("https://cmd.example"));
        assert_eq!(runner_to_hub("ws://127.0.0.1:8080/runner").as_deref(), Some("http://127.0.0.1:8080"));
        assert_eq!(runner_to_hub("nonsense"), None);
        assert_eq!(hub_url(Some(" https://hub.example/ ")).as_deref(), Some("https://hub.example"));
    }
}
