//! Experimental session sources. The transport supplies a fresh connection identity
//! and calls disconnect on EOF. Providers retain credentials and navigation handles.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const VERSION: u8 = 1;
pub const TREE_VERSION: u8 = 2;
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
    ReplaceSessionTree {
        lease: u64,
        revision: u64,
        sessions: Vec<TreeSession>,
        #[serde(default)]
        visits: Vec<Visit>,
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

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub state: State,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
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

/// V2 has a distinct wire type so v1 continues to reject unknown metadata.
#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct TreeSession {
    pub id: String,
    pub title: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
}

#[derive(Default)]
struct Position {
    id: String,
    depth: usize,
    project_id: Option<String>,
    parent_id: Option<String>,
    activity: Option<String>,
}

struct Source {
    version: u8,
    order: Vec<Position>,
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
    pub depth: usize,
    pub project_id: Option<&'a str>,
    pub parent_id: Option<&'a str>,
    pub activity: Option<&'a str>,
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
        if !valid(&s.id, 128) || !valid(&s.title, 256) {
            return Err("invalid session");
        }
        if rows.insert(s.id.clone(), s).is_some() {
            return Err("duplicate session");
        }
    }
    Ok(rows)
}

// Build a deterministic preorder once per snapshot, not on every dial tick.
// Every child has at most one parent. Unreachable rows therefore imply a cycle.
fn tree_order(rows: &[TreeSession]) -> Result<Vec<Position>> {
    if rows.len() > MAX_SESSIONS {
        return Err("too many sessions");
    }
    let mut index = BTreeMap::new();
    for r in rows {
        if !valid(&r.id, 128)
            || !valid(&r.title, 256)
            || r.project_id.as_deref().is_some_and(|s| !valid(s, 128))
            || r.parent_id.as_deref().is_some_and(|s| !valid(s, 128))
            || r.activity.as_deref().is_some_and(|s| !valid(s, 64))
        {
            return Err("invalid session");
        }
        if index.insert(r.id.as_str(), r).is_some() {
            return Err("duplicate session");
        }
    }
    let mut children = BTreeMap::<_, Vec<_>>::new();
    let mut stack = Vec::new();
    for &row in index.values().rev() {
        if let Some(parent) = row.parent_id.as_deref() {
            if index.get(parent).ok_or("missing parent")?.project_id != row.project_id {
                return Err("cross-project parent");
            }
            children.entry(parent).or_default().push(row);
        } else {
            stack.push((row, 0));
        }
    }
    let mut order = Vec::with_capacity(rows.len());
    while let Some((row, depth)) = stack.pop() {
        order.push(Position {
            id: row.id.clone(),
            depth,
            project_id: row.project_id.clone(),
            parent_id: row.parent_id.clone(),
            activity: row.activity.clone(),
        });
        if let Some(group) = children.remove(row.id.as_str()) {
            stack.extend(group.into_iter().map(|r| (r, depth + 1)));
        }
    }
    if order.len() != rows.len() {
        return Err("parent cycle");
    }
    Ok(order)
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
                if !matches!(version, VERSION | TREE_VERSION) {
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
                        version,
                        order: Vec::new(),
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
                let source = self.source_mut(owner, lease, revision, VERSION)?;
                let rows = validate(sessions)?;
                let order = rows
                    .keys()
                    .map(|id| Position {
                        id: id.clone(),
                        ..Default::default()
                    })
                    .collect();
                source.replace(revision, rows, order, visits)
            }
            Method::ReplaceSessionTree {
                lease,
                revision,
                sessions,
                visits,
            } => {
                let source = self.source_mut(owner, lease, revision, TREE_VERSION)?;
                let order = tree_order(&sessions)?;
                let rows = sessions
                    .into_iter()
                    .map(|r| {
                        (
                            r.id.clone(),
                            Session {
                                id: r.id,
                                title: r.title,
                                state: r.state,
                            },
                        )
                    })
                    .collect();
                source.replace(revision, rows, order, visits)
            }
        }
    }

    fn source_mut(
        &mut self,
        owner: Connection,
        lease: u64,
        revision: u64,
        version: u8,
    ) -> Result<&mut Source> {
        let source = self
            .sources
            .get_mut(&lease)
            .filter(|s| s.owner == owner)
            .ok_or("unknown lease")?;
        if source.version != version {
            return Err("wrong snapshot version");
        }
        if revision <= source.revision {
            return Err("stale revision");
        }
        Ok(source)
    }

    pub fn disconnect(&mut self, owner: Connection) {
        self.sources.retain(|_, s| s.owner != owner)
    }

    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.sources.iter().flat_map(|(&lease, s)| {
            s.order.iter().map(move |position| {
                let session = &s.sessions[&position.id];
                Row {
                    depth: position.depth,
                    project_id: position.project_id.as_deref(),
                    parent_id: position.parent_id.as_deref(),
                    activity: position.activity.as_deref(),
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
                }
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
        let key = display.key.as_ref()?;
        let written = display.done.get()?;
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
    key: Option<Binding>,
    done: std::sync::Arc<std::sync::OnceLock<Instant>>,
}

impl Display {
    pub fn binding(&self) -> Option<&Binding> {
        self.key.as_ref()
    }

    pub fn begin(&mut self, key: Binding) -> std::sync::Arc<std::sync::OnceLock<Instant>> {
        self.key = Some(key);
        self.done = Default::default();
        self.done.clone()
    }

    /// Only call after the last packet was successfully written.
    pub fn written(&mut self, ticket: &std::sync::OnceLock<Instant>, at: Instant) {
        let _ = ticket.set(at);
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

impl Source {
    fn replace(
        &mut self,
        revision: u64,
        rows: BTreeMap<String, Session>,
        order: Vec<Position>,
        visits: Vec<Visit>,
    ) -> Result<Accepted> {
        if visits.len() > rows.len() {
            return Err("too many visits");
        }
        let mut recent = BTreeMap::new();
        for v in visits {
            if !rows.contains_key(&v.session_id) || recent.insert(v.session_id, v.at_ms).is_some() {
                return Err("invalid visit");
            }
        }
        self.sessions = rows;
        self.order = order;
        self.visits = recent;
        self.revision = revision;
        Ok(Accepted::Replaced { revision })
    }
}
