//! Experimental session sources. The transport supplies a fresh connection identity
//! and calls disconnect on EOF. Providers retain credentials and navigation handles.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub const VERSION: u8 = 1;
pub const MAX_SESSIONS: usize = 1024;
pub const MAX_LINE: usize = 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Connection(pub u64);

#[derive(Debug, Deserialize, Serialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub method: Method,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "method",
    content = "params",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Method {
    RegisterSessionSource {
        version: u8,
        provider: String,
        instance: String,
        label: String,
    },
    ReplaceSessions {
        lease: u64,
        revision: u64,
        sessions: Vec<Session>,
        #[serde(default)]
        visits: Vec<Visit>,
    },
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Running,
    Blocked,
    Waiting,
    Failed,
    Completed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub state: State,
    pub project_id: Option<String>,
    /// Delegated child only. An independent fork has no parent here.
    pub parent_id: Option<String>,
    pub activity: Option<String>,
    pub progress: Option<f64>,
    pub run_id: Option<String>,
    pub attention_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visit {
    pub session_id: String,
    pub at_ms: u64,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(untagged)]
pub enum Accepted {
    Registered { version: u8, lease: u64 },
    Replaced { revision: u64 },
}

/// Internal identity for a painted surface. Never accept this from the publisher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    lease: u64,
    revision: u64,
    session_id: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Activation {
    pub lease: u64,
    pub revision: u64,
    pub session_id: String,
    pub activation_id: u64,
}

impl Activation {
    pub fn event(&self) -> serde_json::Value {
        serde_json::json!({"type":"event","event":"activate_session","data":self})
    }
}

struct Source {
    owner: Connection,
    provider: String,
    instance: String,
    label: String,
    revision: u64,
    sessions: BTreeMap<String, Session>,
    visits: BTreeMap<String, u64>,
}

#[derive(Debug)]
pub struct Row<'a> {
    pub provider: &'a str,
    pub instance: &'a str,
    pub label: &'a str,
    pub session: &'a Session,
    pub visited: Option<u64>,
    pub binding: Binding,
}

#[derive(Default)]
pub struct Registry {
    sources: BTreeMap<u64, Source>,
    next: u64,
}

fn valid(s: &str, limit: usize) -> bool {
    !s.trim().is_empty() && s.len() <= limit && !s.chars().any(char::is_control)
}

fn validate(sessions: Vec<Session>) -> Result<BTreeMap<String, Session>> {
    if sessions.len() > MAX_SESSIONS {
        return Err("too many sessions");
    }
    let mut rows = BTreeMap::new();
    for s in sessions {
        if !valid(&s.id, 128)
            || !valid(&s.title, 256)
            || [&s.parent_id, &s.project_id, &s.run_id, &s.attention_id]
                .into_iter()
                .flatten()
                .any(|id| !valid(id, 128))
            || s.activity.as_ref().is_some_and(|x| !valid(x, 256))
            || s.progress.is_some_and(|p| !(0.0..=1.0).contains(&p))
        {
            return Err("invalid session");
        }
        if rows.insert(s.id.clone(), s).is_some() {
            return Err("duplicate session");
        }
    }
    let mut checked = BTreeSet::new();
    for key in rows.keys() {
        let mut chain = BTreeSet::new();
        let mut cursor = Some(key);
        while let Some(id) = cursor {
            if checked.contains(id) {
                break;
            }
            if !chain.insert(id) {
                return Err("parent cycle");
            }
            cursor = rows.get(id).ok_or("missing parent")?.parent_id.as_ref();
        }
        checked.extend(chain);
    }
    Ok(rows)
}

impl Registry {
    fn allocate(&mut self) -> Result<u64> {
        self.next = self
            .next
            .checked_add(1)
            .ok_or("identifier space exhausted")?;
        Ok(self.next)
    }

    pub fn apply(&mut self, owner: Connection, method: Method) -> Result<Accepted> {
        match method {
            Method::RegisterSessionSource {
                version,
                provider,
                instance,
                label,
            } => {
                if version != VERSION {
                    return Err("unsupported version");
                }
                if !valid(&provider, 64) || !valid(&instance, 128) || !valid(&label, 128) {
                    return Err("invalid source");
                }
                if self
                    .sources
                    .values()
                    .any(|s| s.provider == provider && s.instance == instance)
                {
                    return Err("source already connected");
                }
                let lease = self.allocate()?;
                self.sources.insert(
                    lease,
                    Source {
                        owner,
                        provider,
                        instance,
                        label,
                        revision: 0,
                        sessions: BTreeMap::new(),
                        visits: BTreeMap::new(),
                    },
                );
                Ok(Accepted::Registered { version, lease })
            }
            Method::ReplaceSessions {
                lease,
                revision,
                sessions,
                visits,
            } => {
                let source = self
                    .sources
                    .get_mut(&lease)
                    .filter(|s| s.owner == owner)
                    .ok_or("unknown lease")?;
                if revision <= source.revision {
                    return Err("stale revision");
                }
                if visits.len() > sessions.len() {
                    return Err("too many visits");
                }
                let rows = validate(sessions)?;
                let mut recent = BTreeMap::new();
                for v in visits {
                    if !rows.contains_key(&v.session_id)
                        || recent.insert(v.session_id, v.at_ms).is_some()
                    {
                        return Err("invalid visit");
                    }
                }
                source.sessions = rows;
                source.visits = recent;
                source.revision = revision;
                Ok(Accepted::Replaced { revision })
            }
        }
    }

    pub fn disconnect(&mut self, owner: Connection) {
        self.sources.retain(|_, s| s.owner != owner)
    }

    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.sources.iter().flat_map(|(&lease, s)| {
            s.sessions.values().map(move |session| Row {
                provider: &s.provider,
                instance: &s.instance,
                label: &s.label,
                session,
                visited: s.visits.get(&session.id).copied(),
                binding: Binding {
                    lease,
                    revision: s.revision,
                    session_id: session.id.clone(),
                },
            })
        })
    }

    pub fn recent(&self) -> Vec<Row<'_>> {
        let mut rows: Vec<_> = self.rows().filter(|r| r.visited.is_some()).collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.visited));
        rows
    }

    pub fn needs_attention(&self, enabled: bool) -> bool {
        enabled
            && self
                .sources
                .values()
                .any(|s| s.sessions.values().any(|r| r.state == State::Waiting))
    }

    /// Deliver only on this connection. Drop on send failure, never replay.
    pub fn press(&mut self, display: &Display, at: Instant) -> Option<(Connection, Activation)> {
        let (key, written) = display.shown.as_ref()?;
        if at.checked_duration_since(*written)? < Duration::from_millis(180) {
            return None;
        }
        let source = self.sources.get(&key.lease)?;
        if source.revision != key.revision || !source.sessions.contains_key(&key.session_id) {
            return None;
        }
        Some((
            source.owner,
            Activation {
                lease: key.lease,
                revision: key.revision,
                session_id: key.session_id.clone(),
                activation_id: self.allocate().ok()?,
            },
        ))
    }
}

/// One per physical control. Submit the ticket alongside the image to the worker.
#[derive(Default)]
pub struct Display {
    pending: Option<std::sync::Arc<Binding>>,
    shown: Option<(Binding, Instant)>,
}

impl Display {
    pub fn begin(&mut self, key: Binding) -> std::sync::Arc<Binding> {
        self.shown = None;
        let ticket = std::sync::Arc::new(key);
        self.pending = Some(ticket.clone());
        ticket
    }
    /// Only call after the last packet was successfully written.
    pub fn written(&mut self, ticket: &std::sync::Arc<Binding>, at: Instant) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| std::sync::Arc::ptr_eq(p, ticket))
        {
            self.pending = None;
            self.shown = Some(((**ticket).clone(), at));
        }
    }
}

impl Registry {
    /// One request from an already authenticated local connection.
    pub fn handle(&mut self, owner: Connection, line: &[u8]) -> Result<serde_json::Value> {
        if line.len() > MAX_LINE {
            return Err("request too large");
        }
        let req: Request = serde_json::from_slice(line).map_err(|_| "invalid request")?;
        Ok(match self.apply(owner, req.method) {
            Ok(result) => serde_json::json!({"type":"response","id":req.id,"result":result}),
            Err(error) => serde_json::json!({"type":"response","id":req.id,"error":error}),
        })
    }
}
