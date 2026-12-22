//! Follows the focused window on Hyprland through its event socket (`.socket2.sock`).

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::controller::Msg;

pub(crate) mod power;

pub fn spawn(controller: Sender<Msg>) {
    thread::Builder::new()
        .name("hyprland".into())
        .spawn(move || {
            let mut warned = false;
            loop {
                match instance_dir().filter(|_| ours()) {
                    Some(dir) => {
                        warned = false;
                        if let Some((class, title)) = active_class(&dir) {
                            let _ = controller.send(Msg::ActiveTitle(title));
                            let _ = controller.send(Msg::ActiveApp(class));
                        }
                        if let Err(e) = watch(&dir, &controller, ours) {
                            log::debug!("hyprland socket: {e}");
                        }
                    }
                    None if !warned => {
                        log::info!("Hyprland not detected; watching for it");
                        warned = true;
                    }
                    None => {}
                }
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("spawn hyprland thread");
}

/// Whether the user sits at Hyprland.
fn ours() -> bool {
    super::desktop() == Some(super::Desktop::Hyprland)
}

fn runtime_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("hypr"))
}

/// The running instance this service's environment names (`$HYPRLAND_INSTANCE_SIGNATURE`).
pub fn named() -> Option<PathBuf> {
    let dir = runtime_dir()?.join(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty())?);
    alive(&dir).then_some(dir)
}

/// The newest running instance, for when the variable is missing (e.g. when started by systemd
/// before Hyprland exported it).
pub fn found() -> Option<PathBuf> {
    newest(&runtime_dir()?)
}

fn instance_dir() -> Option<PathBuf> {
    named().or_else(found)
}

fn newest(runtime: &std::path::Path) -> Option<PathBuf> {
    std::fs::read_dir(runtime)
        .ok()?
        .flatten()
        .filter(|e| alive(&e.path()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Whether an instance directory belongs to a running Hyprland: a crashed one leaves its sockets.
/// `hyprland.lock` starts with the process id; without that file the event socket must answer
/// (not asked otherwise: this runs often, and Hyprland logs every client).
fn alive(dir: &std::path::Path) -> bool {
    let socket = dir.join(".socket2.sock");
    if !socket.exists() {
        return false;
    }
    match std::fs::read_to_string(dir.join("hyprland.lock")) {
        Ok(lock) => lock.lines().next().and_then(|l| l.trim().parse::<u32>().ok()).is_some_and(|pid| PathBuf::from(format!("/proc/{pid}")).exists()),
        Err(_) => UnixStream::connect(socket).is_ok(),
    }
}

/// Report the focused window until the socket closes or `ours` says the user sits elsewhere.
fn watch(dir: &std::path::Path, controller: &Sender<Msg>, ours: impl Fn() -> bool) -> std::io::Result<()> {
    let stream = UnixStream::connect(dir.join(".socket2.sock"))?;
    log::info!("following focused window via Hyprland");
    for line in BufReader::new(stream).lines() {
        let line = line?;
        if let Some((class, title)) = parse_active_window(&line) {
            if !ours() {
                return Ok(());
            }
            let _ = controller.send(Msg::ActiveTitle(title.to_owned()));
            if controller.send(Msg::ActiveApp(class.to_owned())).is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// `activewindow>>kitty,~/src` → (`kitty`, `~/src`). An empty class (desktop focused) is
/// reported too. Titles may hold commas; classes do not.
fn parse_active_window(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("activewindow>>")?;
    Some(rest.split_once(',').unwrap_or((rest, "")))
}

/// Send one command to the request socket (what `hyprctl` does) and return the answer.
fn request(dir: &std::path::Path, command: &str) -> std::io::Result<String> {
    let mut s = UnixStream::connect(dir.join(".socket.sock"))?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    s.write_all(command.as_bytes())?;
    let mut buf = String::new();
    s.read_to_string(&mut buf)?;
    Ok(buf)
}

/// Ask the request socket for the current window: `j/activewindow` returns JSON.
fn active_class(dir: &std::path::Path) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(&request(dir, "j/activewindow").ok()?).ok()?;
    let title = v.get("title").and_then(|t| t.as_str()).unwrap_or_default().to_owned();
    Some((v.get("class")?.as_str()?.to_owned(), title))
}

/// Class and title of all open windows (`j/clients`).
pub fn window_list() -> Result<Vec<(String, String)>> {
    let dir = instance_dir().context("Hyprland is not running")?;
    let clients: Vec<serde_json::Value> = serde_json::from_str(&request(&dir, "j/clients")?)?;
    Ok(clients
        .iter()
        .filter_map(|c| {
            let class = c.get("class")?.as_str()?.to_owned();
            let title = c.get("title").and_then(|t| t.as_str()).unwrap_or_default().to_owned();
            Some((class, title))
        })
        .collect())
}

/// Focus the window of `pid`, or of its nearest ancestor that has one (the terminal a CLI
/// runs in), switching workspace if needed. When that process has several windows, prefer the
/// one whose title contains `title`, else the one focused last.
pub fn raise(pid: u32, title: Option<&str>) -> Result<()> {
    let dir = instance_dir().context("Hyprland is not running")?;
    let clients: Vec<Client> = serde_json::from_str(&request(&dir, "j/clients")?)?;
    let mut p = pid;
    for _ in 0..16 {
        if let Some(c) = pick_window(&clients, p, title) {
            // Hyprland 0.55+ with a Lua config takes Lua dispatchers; older ones the classic form.
            let classic = request(&dir, &format!("dispatch focuswindow address:{}", c.address))?;
            if classic.trim() == "ok" {
                return Ok(());
            }
            let lua = request(&dir, &format!("dispatch hl.dsp.focus({{ window = \"address:{}\" }})", c.address))?;
            if lua.trim() != "ok" {
                bail!("hyprland: {}", classic.trim());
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

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Client {
    pid: u32,
    address: String,
    #[serde(default)]
    title: String,
    /// 0 = focused now.
    #[serde(default)]
    focus_history_id: i64,
}

fn pick_window<'a>(clients: &'a [Client], pid: u32, title: Option<&str>) -> Option<&'a Client> {
    let mut own: Vec<&Client> = clients.iter().filter(|c| c.pid == pid).collect();
    own.sort_by_key(|c| c.focus_history_id);
    let title = title.map(str::to_lowercase).filter(|t| !t.is_empty());
    title.and_then(|t| own.iter().find(|c| c.title.to_lowercase().contains(&t)).copied()).or(own.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events() {
        assert_eq!(parse_active_window("activewindow>>kitty,~/src"), Some(("kitty", "~/src")));
        assert_eq!(parse_active_window("activewindow>>firefox,a, b, c"), Some(("firefox", "a, b, c")));
        assert_eq!(parse_active_window("activewindow>>,"), Some(("", "")));
        assert_eq!(parse_active_window("workspace>>2"), None);
    }

    #[test]
    fn finds_the_newest_running_instance() {
        let runtime = std::env::temp_dir().join(format!("omh-hypr-{}", std::process::id()));
        let instance = |name: &str, pid: Option<u32>| {
            let dir = runtime.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            // Bound and dropped: a socket nobody answers, as a crash leaves it.
            drop(std::os::unix::net::UnixListener::bind(dir.join(".socket2.sock")).unwrap());
            if let Some(pid) = pid {
                std::fs::write(dir.join("hyprland.lock"), format!("{pid}\nwayland-1\n")).unwrap();
            }
            dir
        };
        let live = instance("live", Some(std::process::id()));
        std::thread::sleep(Duration::from_millis(20));
        let crashed = instance("crashed", None);
        let gone = instance("gone", Some(u32::MAX));
        assert!(alive(&live) && !alive(&crashed) && !alive(&gone));
        assert_eq!(newest(&runtime), Some(live), "not the newer ones that no longer run");
        std::fs::remove_dir_all(&runtime).unwrap();
    }

    #[test]
    fn picks_the_session_window() {
        let c = |pid, address: &str, title: &str, focus| Client { pid, address: address.into(), title: title.into(), focus_history_id: focus };
        let clients = [c(1, "a", "✳ Fix the tests", 2), c(1, "b", "vim", 1), c(2, "x", "other", 0)];
        assert_eq!(pick_window(&clients, 1, Some("fix the tests")).unwrap().address, "a");
        assert_eq!(pick_window(&clients, 1, Some("nothing")).unwrap().address, "b");
        assert_eq!(pick_window(&clients, 1, None).unwrap().address, "b");
        assert!(pick_window(&clients, 3, None).is_none());
    }
}
