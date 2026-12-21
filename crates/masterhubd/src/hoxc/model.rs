//! What the service keeps of hox-commander's hub: sessions, machines, projects and accounts,
//! parsed leniently from `/api/state` and the hub's events, and what widgets make of them.

use std::cmp::Reverse;
use std::collections::HashMap;

use masterhub_core::config::{HoxcBucket, HoxcView, SessionSort};
use masterhub_core::ipc::Status;
use serde_json::Value;

/// The longest summary of a prompt, for the dial.
const MAX_SUMMARY: usize = 200;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub machine_id: String,
    pub lifecycle: String,
    pub lifecycle_reason: Option<String>,
    pub agent: String,
    pub model: String,
    pub account_id: String,
    pub thinking: bool,
    pub pending: Vec<Pending>,
    pub pinned: bool,
    pub archived: bool,
    pub seq: i64,
    pub read_seq: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub lifecycle_since: i64,
    pub state_version: i64,
    /// The last message's text, on one line.
    pub last_message: Option<String>,
    /// How much of the context window is used, 0..=1.
    pub context: Option<f32>,
}

/// A permission prompt or a question the session waits on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pending {
    pub request_id: String,
    pub tool: String,
    /// The tool and what it works on, e.g. `Bash: cargo test`.
    pub summary: String,
    /// `AskUserQuestion` with one single-choice question: its text and option labels.
    pub question: Option<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub waking: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    pub used_pct: f32,
    /// Unix seconds.
    pub resets_at: Option<i64>,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Account {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub enabled: bool,
    pub priority: i64,
    pub usage: HashMap<String, Usage>,
}

/// Everything known about the hub.
#[derive(Debug, Clone, Default)]
pub struct Hub {
    pub sessions: HashMap<String, Session>,
    pub machines: HashMap<String, Machine>,
    pub projects: HashMap<String, Project>,
    pub accounts: HashMap<String, Account>,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn int(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or(0)
}

/// One line, at most `max` characters.
pub fn line(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max { one.chars().take(max - 1).collect::<String>() + "…" } else { one }
}

impl Session {
    pub fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str().filter(|id| !id.is_empty())?.to_owned();
        let state = &v["state"];
        let context = state["context_usage"]["percentage"]
            .as_f64()
            .map(|p| p / 100.0)
            .or_else(|| {
                let (used, max) = (state["context_usage"]["totalTokens"].as_f64()?, state["context_usage"]["maxTokens"].as_f64()?);
                (max > 0.0).then(|| used / max)
            })
            .map(|f| f.clamp(0.0, 1.0) as f32);
        Some(Self {
            id,
            title: line(v["title"].as_str().unwrap_or_default(), 120),
            project_id: s(&v["project_id"]),
            machine_id: s(&v["machine_id"]),
            lifecycle: s(&v["lifecycle"]),
            lifecycle_reason: v["lifecycle_reason"].as_str().map(str::to_owned),
            agent: v["agent"].as_str().unwrap_or("claude").to_owned(),
            model: s(&v["model"]),
            account_id: s(&v["account_id"]),
            thinking: state["thinking"].as_bool().unwrap_or(false),
            pending: state["pending_requests"].as_array().map(|a| a.iter().filter_map(Pending::parse).collect()).unwrap_or_default(),
            pinned: v["pinned"].as_bool().unwrap_or(false),
            archived: v["archived"].as_bool().unwrap_or(false),
            seq: int(&v["seq"]),
            read_seq: int(&v["read_seq"]),
            created_at: int(&v["created_at"]),
            updated_at: int(&v["updated_at"]),
            lifecycle_since: int(&v["lifecycle_since"]),
            state_version: int(&v["state_version"]),
            last_message: v["last_message"]["text"].as_str().map(|t| line(t, MAX_SUMMARY)).filter(|t| !t.is_empty()),
            context,
        })
    }

    /// Its process runs (or is starting, or its machine is waking for it).
    pub fn live(&self) -> bool {
        matches!(self.lifecycle.as_str(), "starting" | "running" | "idle" | "limited" | "waking_host" | "observed")
    }

    /// Prompts only count while the process that asked still runs.
    pub fn waiting_prompts(&self) -> &[Pending] {
        if matches!(self.lifecycle.as_str(), "starting" | "running" | "idle") { &self.pending } else { &[] }
    }

    pub fn unread(&self) -> bool {
        self.seq > self.read_seq
    }

    pub fn needs_you(&self) -> bool {
        !self.waiting_prompts().is_empty() || self.lifecycle == "limited"
    }

    /// What it means for the Base status light; `None`: nothing to show.
    pub fn status(&self, machine_online: bool) -> Option<Status> {
        if !machine_online && self.live() {
            return None;
        }
        if self.needs_you() {
            return Some(Status::Attention);
        }
        match self.lifecycle.as_str() {
            "starting" | "running" | "waking_host" => Some(Status::Working),
            "idle" if self.thinking => Some(Status::Working),
            "idle" if self.unread() => Some(Status::Ready),
            _ => None,
        }
    }

    /// The state as hox-commander's own badge says it.
    pub fn badge(&self, machine_online: bool) -> Badge {
        let live = matches!(self.lifecycle.as_str(), "starting" | "running" | "idle");
        if self.lifecycle == "stopped" && self.lifecycle_reason.as_deref() == Some("transport_lost") {
            return Badge::Reconnecting;
        }
        match self.lifecycle.as_str() {
            "waking_host" => return Badge::Waking,
            "observed" => return Badge::Observed,
            _ => {}
        }
        if live && !machine_online {
            return Badge::Offline;
        }
        if let Some(p) = self.waiting_prompts().first() {
            return if p.tool == "AskUserQuestion" { Badge::Question } else { Badge::Permission };
        }
        match self.lifecycle.as_str() {
            "starting" => Badge::Starting,
            "running" => Badge::Thinking,
            "idle" if self.thinking => Badge::Thinking,
            "idle" => Badge::YourTurn,
            "limited" => Badge::Limited,
            "error" => Badge::Error,
            _ => Badge::Stopped,
        }
    }
}

/// A session's state, as hox-commander shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Starting,
    Thinking,
    YourTurn,
    Question,
    Permission,
    Limited,
    Error,
    Stopped,
    Offline,
    Reconnecting,
    Observed,
    Waking,
}

impl Badge {
    pub fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Thinking => "Thinking",
            Self::YourTurn => "Your turn",
            Self::Question => "Question",
            Self::Permission => "Permission",
            Self::Limited => "Limited",
            Self::Error => "Error",
            Self::Stopped => "Stopped",
            Self::Offline => "Offline",
            Self::Reconnecting => "Reconnecting",
            Self::Observed => "Observed",
            Self::Waking => "Waking",
        }
    }
}

impl Pending {
    pub fn parse(v: &Value) -> Option<Self> {
        let request_id = v["request_id"].as_str().filter(|id| !id.is_empty())?.to_owned();
        let req = &v["request"];
        let tool = req["tool_name"].as_str().or(v["subtype"].as_str()).unwrap_or("Tool").to_owned();
        let input = &req["input"];
        let question = (tool == "AskUserQuestion").then(|| single_question(input)).flatten();
        let asked = input["questions"][0]["question"].as_str().filter(|q| !q.trim().is_empty());
        let summary = match (&question, asked) {
            (Some((q, _)), _) => line(q, MAX_SUMMARY),
            (None, Some(q)) if tool == "AskUserQuestion" => line(q, MAX_SUMMARY),
            _ => summarize(&tool, input),
        };
        Some(Self { request_id, tool, summary, question })
    }
}

/// One single-choice question with options, as the keypad can answer it.
fn single_question(input: &Value) -> Option<(String, Vec<String>)> {
    let qs = input["questions"].as_array()?;
    let [q] = qs.as_slice() else { return None };
    if q["multiSelect"].as_bool() == Some(true) {
        return None;
    }
    let text = q["question"].as_str().filter(|t| !t.trim().is_empty())?.to_owned();
    let options: Vec<String> = q["options"].as_array()?.iter().filter_map(|o| o["label"].as_str().map(str::to_owned)).collect();
    (!options.is_empty()).then_some((text, options))
}

/// `Bash: cargo test`, `Edit: main.rs`, ...
pub fn summarize(tool: &str, input: &Value) -> String {
    // Codex sends a command as its argument list.
    let argv = input["command"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "));
    let field = |k: &str| match (k, &argv) {
        ("command", Some(a)) if !a.trim().is_empty() => Some(a.as_str()),
        _ => input[k].as_str().filter(|v| !v.trim().is_empty()),
    };
    let file = || field("file_path").or_else(|| field("notebook_path")).or_else(|| field("path")).map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p));
    let name = tool.rsplit("__").next().unwrap_or(tool);
    let target = match tool {
        "Edit" | "MultiEdit" | "Write" | "Read" | "NotebookEdit" => file(),
        "Bash" | "exec_command" | "shell" => field("command").or_else(|| field("description")),
        "Grep" | "Glob" => field("pattern"),
        "WebFetch" => field("url").map(|u| u.split('/').nth(2).unwrap_or(u)),
        "WebSearch" => field("query"),
        "Agent" | "Task" => field("description"),
        "ExitPlanMode" => Some("approve the plan"),
        _ => field("description").or_else(|| field("command")).or_else(file),
    };
    line(&match target {
        Some(t) => format!("{name}: {t}"),
        None => name.to_owned(),
    }, MAX_SUMMARY)
}

impl Machine {
    pub fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str().filter(|id| !id.is_empty())?.to_owned();
        let name = v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_owned();
        Some(Self { id, name, online: v["online"].as_bool().unwrap_or(false), waking: !v["waking"].is_null() })
    }
}

impl Project {
    pub fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str().filter(|id| !id.is_empty())?.to_owned();
        let name = v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_owned();
        Some(Self { id, name })
    }
}

impl Usage {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            used_pct: v["used_pct"].as_f64()? as f32,
            resets_at: v["resets_at"].as_i64().or_else(|| v["resets_at_s"].as_i64()),
            status: s(&v["status"]),
        })
    }
}

impl Account {
    pub fn parse(v: &Value) -> Option<Self> {
        let id = v["id"].as_str().filter(|id| !id.is_empty())?.to_owned();
        let usage = v["usage"]
            .as_object()
            .map(|o| o.iter().filter_map(|(k, u)| Some((k.clone(), Usage::parse(u)?))).collect())
            .unwrap_or_default();
        Some(Self {
            label: v["label"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_owned(),
            id,
            provider: v["provider"].as_str().unwrap_or("claude").to_owned(),
            enabled: v["enabled"].as_bool().unwrap_or(true),
            priority: int(&v["priority"]),
            usage,
        })
    }
}

fn by_id<T>(list: &Value, parse: impl Fn(&Value) -> Option<T>, id: impl Fn(&T) -> String) -> HashMap<String, T> {
    list.as_array().map(|a| a.iter().filter_map(&parse).map(|x| (id(&x), x)).collect()).unwrap_or_default()
}

/// Whether `want` names this (by id or name, ignoring case).
fn names(want: &str, id: &str, name: &str) -> bool {
    let want = want.trim();
    want.eq_ignore_ascii_case(id) || want.eq_ignore_ascii_case(name)
}

impl Hub {
    /// Everything from `/api/state`.
    pub fn from_state(v: &Value) -> Self {
        let mut hub = Self {
            sessions: by_id(&v["sessions"], Session::parse, |s| s.id.clone()),
            machines: by_id(&v["machines"], Machine::parse, |m| m.id.clone()),
            projects: by_id(&v["projects"], Project::parse, |p| p.id.clone()),
            accounts: by_id(&v["accounts"], Account::parse, |a| a.id.clone()),
        };
        hub.sessions.retain(|_, s| !s.archived);
        hub
    }

    /// Apply one event from `/api/events`; whether anything the service shows changed.
    pub fn apply(&mut self, kind: &str, data: &Value) -> bool {
        match kind {
            "session-added" | "session-updated" => {
                let Some(new) = Session::parse(data) else { return false };
                if new.archived {
                    return self.sessions.remove(&new.id).is_some();
                }
                match self.sessions.get(&new.id) {
                    // An event older than the state it follows (loaded after it was sent).
                    Some(old) if (old.updated_at, old.state_version) > (new.updated_at, new.state_version) => false,
                    Some(old) if *old == new => false,
                    _ => {
                        self.sessions.insert(new.id.clone(), new);
                        true
                    }
                }
            }
            "session-removed" => data["id"].as_str().or(data["session_id"].as_str()).is_some_and(|id| self.sessions.remove(id).is_some()),
            "machine-updated" => Machine::parse(data).is_some_and(|m| self.machines.insert(m.id.clone(), m.clone()).as_ref() != Some(&m)),
            "project-added" | "project-updated" => Project::parse(data).is_some_and(|p| self.projects.insert(p.id.clone(), p.clone()).as_ref() != Some(&p)),
            "project-removed" => data["id"].as_str().is_some_and(|id| self.projects.remove(id).is_some()),
            "account-updated" => Account::parse(data).is_some_and(|a| self.accounts.insert(a.id.clone(), a.clone()).as_ref() != Some(&a)),
            "usage-updated" => {
                let (Some(id), Some(bucket), Some(u)) = (data["account_id"].as_str(), data["bucket"].as_str(), Usage::parse(data)) else {
                    return false;
                };
                let Some(a) = self.accounts.get_mut(id) else { return false };
                a.usage.insert(bucket.to_owned(), u.clone()) != Some(u)
            }
            _ => false,
        }
    }

    pub fn machine_online(&self, s: &Session) -> bool {
        self.machines.get(&s.machine_id).is_none_or(|m| m.online)
    }

    pub fn machine_name(&self, id: &str) -> String {
        self.machines.get(id).map_or_else(|| id.to_owned(), |m| m.name.clone())
    }

    pub fn find_machine(&self, want: &str) -> Option<&Machine> {
        self.machines.values().find(|m| names(want, &m.id, &m.name))
    }

    pub fn find_project(&self, want: &str) -> Option<&Project> {
        self.projects.values().find(|p| names(want, &p.id, &p.name))
    }

    /// The account a usage widget shows: `want` (label or id), else the first enabled Claude
    /// account by priority.
    pub fn find_account(&self, want: Option<&str>) -> Option<&Account> {
        match want.filter(|w| !w.trim().is_empty()) {
            Some(w) => self.accounts.values().find(|a| names(w, &a.id, &a.label)),
            None => {
                let mut v: Vec<&Account> = self.accounts.values().filter(|a| a.enabled && a.provider == "claude").collect();
                v.sort_by_key(|a| (a.priority, a.label.clone()));
                v.into_iter().next()
            }
        }
    }

    pub fn usage(&self, account: Option<&str>, bucket: HoxcBucket) -> Option<(&Account, &Usage)> {
        let a = self.find_account(account)?;
        Some((a, a.usage.get(bucket.key())?))
    }

    /// The sessions of `view`, narrowed by machine, project and agent, in `sort` order.
    pub fn list(&self, filter: &Filter, sort: SessionSort) -> Vec<&Session> {
        let mut v: Vec<&Session> = self
            .sessions
            .values()
            .filter(|s| match filter.view {
                HoxcView::Active => s.live(),
                HoxcView::Attention => s.needs_you(),
                HoxcView::Unread => s.live() && s.unread(),
                HoxcView::Pinned => s.pinned,
                HoxcView::Recent => true,
            })
            .filter(|s| {
                filter.machine.as_deref().is_none_or(|m| names(m, &s.machine_id, &self.machine_name(&s.machine_id)))
                    && filter.project.as_deref().is_none_or(|p| {
                        names(p, &s.project_id, self.projects.get(&s.project_id).map_or("", |p| p.name.as_str()))
                    })
                    && filter.agent.as_deref().is_none_or(|a| a.trim().eq_ignore_ascii_case(&s.agent))
            })
            .collect();
        let recency = |s: &Session| s.updated_at;
        if filter.view == HoxcView::Recent {
            v.sort_by_key(|s| (Reverse(recency(s)), s.id.clone()));
            return v;
        }
        match sort {
            SessionSort::Started => v.sort_by_key(|s| (s.created_at, s.id.clone())),
            SessionSort::Changed => v.sort_by_key(|s| (Reverse(s.lifecycle_since.max(s.updated_at)), s.id.clone())),
            SessionSort::Urgent => v.sort_by_key(|s| {
                let rank = match s.status(self.machine_online(s)) {
                    Some(Status::Attention) => 0,
                    Some(Status::Ready) => 1,
                    Some(Status::Working) => 2,
                    None => 3,
                };
                (rank, Reverse(recency(s)), s.id.clone())
            }),
        }
        v
    }

    /// The first session that waits for you.
    pub fn first_attention(&self) -> Option<&Session> {
        let all = Filter { view: HoxcView::Attention, ..Filter::default() };
        self.list(&all, SessionSort::Urgent).into_iter().next()
    }

    /// The most urgent status of every session, for the Base.
    pub fn statuses(&self) -> impl Iterator<Item = Status> + '_ {
        self.sessions.values().filter_map(|s| s.status(self.machine_online(s)))
    }
}

/// Which sessions a `hoxc_session` widget pages through.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    pub view: HoxcView,
    pub machine: Option<String>,
    pub project: Option<String>,
    pub agent: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, lifecycle: &str) -> Value {
        json!({"id": id, "title": format!("Session {id}"), "machine_id": "m1", "project_id": "p1", "lifecycle": lifecycle,
               "agent": "claude", "seq": 3, "read_seq": 3, "updated_at": 100, "created_at": 1,
               "state": {"thinking": false, "pending_requests": []}})
    }

    fn hub(sessions: Vec<Value>) -> Hub {
        Hub::from_state(&json!({
            "sessions": sessions,
            "machines": [{"id": "m1", "name": "desk", "online": true, "waking": null}, {"id": "m2", "name": "nas", "online": false}],
            "projects": [{"id": "p1", "name": "openmasterhub"}],
            "accounts": [
                {"id": "a2", "label": "Team", "provider": "claude", "enabled": true, "priority": 2, "usage": {}},
                {"id": "a1", "label": "Pro", "provider": "claude", "enabled": true, "priority": 1,
                 "usage": {"five_hour": {"used_pct": 43.0, "resets_at": 5000, "status": "allowed"}}},
                {"id": "c1", "label": "GPT", "provider": "codex", "enabled": true, "priority": 0, "usage": {}}
            ],
        }))
    }

    #[test]
    fn badges_follow_hox_commander() {
        let mut s = Session::parse(&session("a", "idle")).unwrap();
        assert_eq!(s.badge(true), Badge::YourTurn);
        assert_eq!(s.status(true), None, "read");
        s.seq = 4;
        assert_eq!(s.status(true), Some(Status::Ready));
        s.thinking = true;
        assert_eq!((s.badge(true), s.status(true)), (Badge::Thinking, Some(Status::Working)));
        s.pending = vec![Pending { request_id: "r".into(), tool: "Bash".into(), ..Default::default() }];
        assert_eq!((s.badge(true), s.status(true)), (Badge::Permission, Some(Status::Attention)));
        assert_eq!((s.badge(false), s.status(false)), (Badge::Offline, None));
        s.lifecycle = "stopped".into();
        assert_eq!((s.badge(true), s.status(true)), (Badge::Stopped, None), "a stopped session's prompt is gone");
        s.lifecycle_reason = Some("transport_lost".into());
        assert_eq!(s.badge(true), Badge::Reconnecting);
        s.lifecycle = "limited".into();
        assert_eq!((s.badge(true), s.status(true)), (Badge::Limited, Some(Status::Attention)));
    }

    #[test]
    fn prompts_are_summarized_and_single_questions_answerable() {
        let bash = Pending::parse(&json!({"request_id": "1", "request": {"tool_name": "Bash", "input": {"command": "cargo test\n--locked"}}})).unwrap();
        assert_eq!(bash.summary, "Bash: cargo test --locked");
        assert_eq!(bash.question, None);
        let argv = Pending::parse(&json!({"request_id": "4", "request": {"tool_name": "exec_command", "input": {"command": ["bash", "-lc", "ls"]}}})).unwrap();
        assert_eq!(argv.summary, "exec_command: bash -lc ls");
        let edit = Pending::parse(&json!({"request_id": "2", "request": {"tool_name": "Edit", "input": {"file_path": "/a/b/main.rs"}}})).unwrap();
        assert_eq!(edit.summary, "Edit: main.rs");
        let q = |multi: bool, n: usize| json!({"request_id": "3", "request": {"tool_name": "AskUserQuestion", "input": {"questions":
            (0..n).map(|_| json!({"question": "Which?", "multiSelect": multi, "options": [{"label": "A"}, {"label": "B"}]})).collect::<Vec<_>>()}}});
        assert_eq!(Pending::parse(&q(false, 1)).unwrap().question, Some(("Which?".into(), vec!["A".into(), "B".into()])));
        assert_eq!(Pending::parse(&q(true, 1)).unwrap().question, None);
        assert_eq!(Pending::parse(&q(false, 2)).unwrap().question, None);
        assert!(Pending::parse(&json!({"request": {}})).is_none());
    }

    #[test]
    fn views_filter_and_sort() {
        let mut waiting = session("w", "idle");
        waiting["state"]["pending_requests"] = json!([{"request_id": "r", "request": {"tool_name": "Bash", "input": {}}}]);
        waiting["updated_at"] = json!(10);
        let mut unread = session("u", "idle");
        unread["seq"] = json!(9);
        let mut working = session("r", "running");
        working["updated_at"] = json!(200);
        working["machine_id"] = json!("m2");
        let mut archived = session("x", "idle");
        archived["archived"] = json!(true);
        let h = hub(vec![waiting, unread, working, session("s", "stopped"), archived]);
        let ids = |f: Filter, sort| h.list(&f, sort).iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(Filter::default(), SessionSort::Urgent), ["w", "u", "r"], "offline machine: no status, last");
        assert_eq!(ids(Filter { view: HoxcView::Attention, ..Default::default() }, SessionSort::Urgent), ["w"]);
        assert_eq!(ids(Filter { view: HoxcView::Unread, ..Default::default() }, SessionSort::Urgent), ["u"]);
        assert_eq!(ids(Filter { view: HoxcView::Recent, ..Default::default() }, SessionSort::Urgent), ["r", "s", "u", "w"], "ties by id");
        assert_eq!(ids(Filter { machine: Some("NAS".into()), ..Default::default() }, SessionSort::Urgent), ["r"]);
        assert_eq!(ids(Filter { project: Some("openmasterhub".into()), agent: Some("codex".into()), ..Default::default() }, SessionSort::Urgent), Vec::<String>::new());
        assert_eq!(h.first_attention().map(|s| s.id.as_str()), Some("w"));
        assert_eq!(h.statuses().max(), Some(Status::Attention));
    }

    #[test]
    fn events_update_and_stale_ones_are_ignored() {
        let mut h = hub(vec![session("a", "idle")]);
        let mut newer = session("a", "running");
        newer["updated_at"] = json!(101);
        assert!(h.apply("session-updated", &newer));
        assert!(!h.apply("session-updated", &newer), "unchanged");
        assert!(!h.apply("session-updated", &session("a", "idle")), "older than what is known");
        assert_eq!(h.sessions["a"].lifecycle, "running");
        let mut gone = newer.clone();
        gone["archived"] = json!(true);
        gone["updated_at"] = json!(102);
        assert!(h.apply("session-updated", &gone));
        assert!(h.sessions.is_empty());
        assert!(h.apply("usage-updated", &json!({"account_id": "a1", "bucket": "five_hour", "used_pct": 50.0, "resets_at": 6000, "status": "allowed_warning"})));
        assert_eq!(h.usage(None, HoxcBucket::FiveHour).map(|(a, u)| (a.label.as_str(), u.used_pct)), Some(("Pro", 50.0)));
        assert_eq!(h.usage(Some("team"), HoxcBucket::FiveHour), None, "no data for that bucket");
        assert!(h.apply("machine-updated", &json!({"id": "m2", "name": "nas", "online": true})));
        assert!(h.machines["m2"].online);
    }
}
