//! Follows the focused window on Sway through its IPC socket (the i3 protocol: `SWAYSOCK`).

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::controller::Msg;

const MAGIC: &[u8] = b"i3-ipc";
const RUN_COMMAND: u32 = 0;
const SUBSCRIBE: u32 = 2;
const GET_TREE: u32 = 4;
/// Events have the high bit set; these are the event types after it.
const EVENT_WORKSPACE: u32 = 0x8000_0000;
const EVENT_WINDOW: u32 = 0x8000_0003;

pub fn spawn(controller: Sender<Msg>) {
    thread::Builder::new()
        .name("sway".into())
        .spawn(move || {
            let mut warned = false;
            loop {
                match socket_path() {
                    Some(path) => {
                        warned = false;
                        if let Err(e) = watch(&path, &controller) {
                            log::debug!("sway socket: {e}");
                        }
                    }
                    None if !warned => {
                        log::debug!("Sway not detected; watching for it");
                        warned = true;
                    }
                    None => {}
                }
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("spawn sway thread");
}

/// Whether a Sway instance is running.
pub fn running() -> bool {
    socket_path().is_some()
}

/// `$SWAYSOCK`, or the newest `sway-ipc.*.sock` in `$XDG_RUNTIME_DIR` when the variable is
/// missing (e.g. when started by systemd before Sway exported it).
fn socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SWAYSOCK").map(PathBuf::from)
        && UnixStream::connect(&p).is_ok()
    {
        return Some(p);
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let mut socks: Vec<_> = std::fs::read_dir(runtime)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("sway-ipc.") && n.ends_with(".sock")))
        .filter_map(|e| Some((e.metadata().and_then(|m| m.modified()).ok()?, e.path())))
        .collect();
    socks.sort();
    // A crashed Sway leaves its socket behind: take the newest one that answers.
    socks.into_iter().rev().map(|(_, p)| p).find(|p| UnixStream::connect(p).is_ok())
}

fn send(s: &mut UnixStream, kind: u32, payload: &str) -> std::io::Result<()> {
    let mut msg = Vec::with_capacity(14 + payload.len());
    msg.extend_from_slice(MAGIC);
    msg.extend_from_slice(&(payload.len() as u32).to_ne_bytes());
    msg.extend_from_slice(&kind.to_ne_bytes());
    msg.extend_from_slice(payload.as_bytes());
    s.write_all(&msg)
}

/// One message: its type and JSON payload.
fn recv(s: &mut UnixStream) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 14];
    s.read_exact(&mut head)?;
    if &head[..6] != MAGIC {
        return Err(std::io::Error::other("not an i3-ipc message"));
    }
    let len = u32::from_ne_bytes(head[6..10].try_into().unwrap()) as usize;
    let kind = u32::from_ne_bytes(head[10..14].try_into().unwrap());
    let mut body = vec![0u8; len];
    s.read_exact(&mut body)?;
    Ok((kind, serde_json::from_slice(&body).map_err(std::io::Error::other)?))
}

/// Send one request on a fresh connection and return the answer (what `swaymsg` does).
fn request(kind: u32, payload: &str) -> Result<Value> {
    let path = socket_path().context("Sway is not running")?;
    let mut s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    send(&mut s, kind, payload)?;
    Ok(recv(&mut s)?.1)
}

fn watch(path: &std::path::Path, controller: &Sender<Msg>) -> std::io::Result<()> {
    let mut s = UnixStream::connect(path)?;
    send(&mut s, SUBSCRIBE, r#"["window","workspace"]"#)?;
    let (_, ok) = recv(&mut s)?;
    if ok.get("success").and_then(Value::as_bool) != Some(true) {
        return Err(std::io::Error::other(format!("subscribe refused: {ok}")));
    }
    log::info!("following focused window via Sway");
    let report = |w: Option<Window>| {
        let w = w.unwrap_or_default();
        let _ = controller.send(Msg::ActiveTitle(w.title));
        controller.send(Msg::ActiveApp(w.class)).is_ok()
    };
    if let Ok(tree) = request(GET_TREE, "")
        && !report(focused(&tree))
    {
        return Ok(());
    }
    loop {
        let (kind, ev) = recv(&mut s)?;
        let change = ev.get("change").and_then(Value::as_str).unwrap_or_default();
        let keep = match (kind, change) {
            // A window got focus, or the focused one changed its title or app id.
            (EVENT_WINDOW, "focus") => report(ev.get("container").and_then(window)),
            (EVENT_WINDOW, "title") if ev.pointer("/container/focused").and_then(Value::as_bool) == Some(true) => {
                report(ev.get("container").and_then(window))
            }
            // Focus that moved to an empty workspace, or off a window that closed, sends no
            // window event: ask which window (if any) has focus now.
            (EVENT_WINDOW, "close") | (EVENT_WORKSPACE, "focus") => match request(GET_TREE, "") {
                Ok(tree) => report(focused(&tree)),
                Err(_) => true,
            },
            _ => true,
        };
        if !keep {
            return Ok(());
        }
    }
}

/// A window: a node with a pid. Wayland windows have an `app_id`, XWayland ones a class.
#[derive(Debug, Default, PartialEq, Eq)]
struct Window {
    class: String,
    title: String,
    id: i64,
    pid: u32,
    focused: bool,
}

fn window(node: &Value) -> Option<Window> {
    let pid = u32::try_from(node.get("pid")?.as_u64()?).ok()?;
    let class = node
        .get("app_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| node.pointer("/window_properties/class").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned();
    Some(Window {
        class,
        title: node.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        id: node.get("id").and_then(Value::as_i64).unwrap_or_default(),
        pid,
        focused: node.get("focused").and_then(Value::as_bool).unwrap_or_default(),
    })
}

/// Every window in the tree, depth first (tiled, then floating, at each level).
fn windows(node: &Value, out: &mut Vec<Window>) {
    if let Some(w) = window(node) {
        out.push(w);
    }
    for key in ["nodes", "floating_nodes"] {
        for child in node.get(key).and_then(Value::as_array).into_iter().flatten() {
            windows(child, out);
        }
    }
}

/// The focused window, or `None` when an empty workspace has focus.
fn focused(tree: &Value) -> Option<Window> {
    let mut all = Vec::new();
    windows(tree, &mut all);
    all.into_iter().find(|w| w.focused)
}

/// Class and title of all open windows.
pub fn window_list() -> Result<Vec<(String, String)>> {
    let mut all = Vec::new();
    windows(&request(GET_TREE, "")?, &mut all);
    Ok(all.into_iter().map(|w| (w.class, w.title)).collect())
}

/// Focus the window of `pid`, or of its nearest ancestor that has one (the terminal a CLI
/// runs in), switching workspace if needed. When that process has several windows, prefer the
/// one whose title contains `title`, else the focused one, else the first.
pub fn raise(pid: u32, title: Option<&str>) -> Result<()> {
    let mut all = Vec::new();
    windows(&request(GET_TREE, "")?, &mut all);
    let mut p = pid;
    for _ in 0..16 {
        if let Some(w) = pick_window(&all, p, title) {
            let answer = request(RUN_COMMAND, &format!("[con_id={}] focus", w.id))?;
            let ok = answer.pointer("/0/success").and_then(Value::as_bool) == Some(true);
            if !ok {
                bail!("sway: {}", answer.pointer("/0/error").and_then(Value::as_str).unwrap_or("focus failed"));
            }
            return Ok(());
        }
        p = match super::parent_pid(p) {
            Some(pp) if pp > 1 => pp,
            _ => break,
        };
    }
    bail!("no window found for process {pid} or its parents")
}

fn pick_window<'a>(all: &'a [Window], pid: u32, title: Option<&str>) -> Option<&'a Window> {
    let own: Vec<&Window> = all.iter().filter(|w| w.pid == pid).collect();
    let title = title.map(str::to_lowercase).filter(|t| !t.is_empty());
    title
        .and_then(|t| own.iter().find(|w| w.title.to_lowercase().contains(&t)).copied())
        .or_else(|| own.iter().find(|w| w.focused).copied())
        .or(own.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trimmed `swaymsg -t get_tree`: one Wayland window, one XWayland window floating on
    /// another workspace, and the scratchpad's empty workspace.
    const TREE: &str = r#"{"id":1,"type":"root","name":"root","nodes":[
        {"id":3,"type":"output","name":"HEADLESS-1","nodes":[
            {"id":4,"type":"workspace","name":"1","focused":false,"nodes":[
                {"id":7,"type":"con","name":"~/src","app_id":"foot","pid":100,"focused":true,"nodes":[],"floating_nodes":[]}
            ],"floating_nodes":[]},
            {"id":5,"type":"workspace","name":"2","nodes":[],"floating_nodes":[
                {"id":9,"type":"floating_con","name":"Steam","app_id":null,"pid":200,"focused":false,
                 "window_properties":{"class":"steam","instance":"steam"},"nodes":[],"floating_nodes":[]}
            ]}
        ]},
        {"id":2,"type":"output","name":"__i3","nodes":[{"id":6,"type":"workspace","name":"__i3_scratch","nodes":[],"floating_nodes":[]}]}
    ]}"#;

    fn tree() -> Value {
        serde_json::from_str(TREE).unwrap()
    }

    #[test]
    fn finds_windows_and_focus() {
        let mut all = Vec::new();
        windows(&tree(), &mut all);
        let names: Vec<_> = all.iter().map(|w| (w.class.as_str(), w.title.as_str())).collect();
        assert_eq!(names, [("foot", "~/src"), ("steam", "Steam")]);
        assert_eq!(focused(&tree()).unwrap().class, "foot");
        // An empty workspace has focus: no window.
        let empty: Value = serde_json::from_str(r#"{"id":1,"nodes":[{"id":4,"type":"workspace","focused":true,"nodes":[]}]}"#).unwrap();
        assert_eq!(focused(&empty), None);
    }

    #[test]
    fn picks_the_session_window() {
        let w = |id, pid, title: &str, focused| Window { class: "foot".into(), title: title.into(), id, pid, focused };
        let all = [w(1, 1, "✳ Fix the tests", false), w(2, 1, "vim", true), w(3, 2, "other", false)];
        assert_eq!(pick_window(&all, 1, Some("fix the tests")).unwrap().id, 1);
        assert_eq!(pick_window(&all, 1, Some("nothing")).unwrap().id, 2);
        assert_eq!(pick_window(&all, 1, None).unwrap().id, 2);
        assert!(pick_window(&all, 3, None).is_none());
    }

    #[test]
    fn frames_messages() {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        send(&mut a, GET_TREE, r#"{"x":1}"#).unwrap();
        assert_eq!(recv(&mut b).unwrap(), (GET_TREE, serde_json::json!({"x": 1})));
    }
}

/// Against a running Sway (`SWAYSOCK` set) with a window open by a process named in
/// `OMH_SWAY_PID`: lists the windows and focuses that one.
/// `OMH_SWAY_PID=<pid> cargo test -p masterhubd -- --ignored live_sway`.
#[cfg(test)]
#[test]
#[ignore]
fn live_sway_raises_a_window() {
    let pid: u32 = std::env::var("OMH_SWAY_PID").unwrap().parse().unwrap();
    assert!(running());
    assert!(!window_list().unwrap().is_empty());
    raise(pid, None).unwrap();
    let mut all = Vec::new();
    windows(&request(GET_TREE, "").unwrap(), &mut all);
    assert_eq!(all.iter().find(|w| w.focused).map(|w| w.pid), Some(pid));
}
