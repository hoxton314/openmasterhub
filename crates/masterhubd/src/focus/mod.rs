//! Follows the focused application and reports it to the controller (`Msg::ActiveApp`) for
//! per-app profiles. Linux: the window class (or Wayland app id) from Hyprland, Sway, or KWin on
//! KDE Plasma. Windows:
//! the focused program's exe name (`obs64.exe`). macOS: the frontmost app's bundle id
//! (`com.obsproject.obs-studio`). Also brings a process's window to the front
//! (`raise`) and lists the apps with open windows (`open_apps`).

#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(target_os = "linux")]
pub(crate) use hyprland::power::spawn as spawn_power;
#[cfg(target_os = "linux")]
mod kde;
#[cfg(target_os = "linux")]
mod sway;

/// A Linux desktop whose windows can be followed.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Hyprland,
    Sway,
    Kwin,
}

/// The desktop the user sits at. Other compositors of the same user can run next to it (nested in
/// a window, headless for tests or streaming), and their windows must not switch profiles. So
/// first the one this service's environment names, then KWin, which owns a name on the session
/// bus, and only then whichever left a socket in `$XDG_RUNTIME_DIR` (the service may have been
/// started before the compositor exported its variables).
#[cfg(target_os = "linux")]
fn desktop() -> Option<Desktop> {
    if hyprland::named().is_some() {
        Some(Desktop::Hyprland)
    } else if sway::named().is_some() {
        Some(Desktop::Sway)
    } else if kde::running() {
        Some(Desktop::Kwin)
    } else if hyprland::found().is_some() {
        Some(Desktop::Hyprland)
    } else {
        sway::found().map(|_| Desktop::Sway)
    }
}

/// Start every Linux focus source. Each one stays idle until its desktop is the user's.
#[cfg(target_os = "linux")]
pub fn spawn(controller: std::sync::mpsc::Sender<crate::controller::Msg>) {
    kde::spawn(controller.clone());
    sway::spawn(controller.clone());
    hyprland::spawn(controller);
}

/// Focus the window of a process, or of its nearest ancestor that has one.
#[cfg(target_os = "linux")]
pub fn raise(pid: u32, title: Option<&str>) -> anyhow::Result<()> {
    match desktop() {
        Some(Desktop::Hyprland) => hyprland::raise(pid, title),
        Some(Desktop::Sway) => sway::raise(pid, title),
        _ => kde::raise(pid, title),
    }
}

/// How the focused window is found (`get_system_info`), if any backend applies.
#[cfg(target_os = "linux")]
pub fn backend() -> Option<&'static str> {
    match desktop() {
        Some(Desktop::Hyprland) => Some("hyprland"),
        Some(Desktop::Sway) => Some("sway"),
        Some(Desktop::Kwin) => Some("kwin"),
        None => {
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            desktop.split(':').any(|d| d.eq_ignore_ascii_case("kde")).then_some("kwin")
        }
    }
}

#[cfg(windows)]
pub fn backend() -> Option<&'static str> {
    Some("win32")
}

#[cfg(target_os = "macos")]
pub fn backend() -> Option<&'static str> {
    Some("macos")
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn backend() -> Option<&'static str> {
    None
}

/// Name of a running program, for the claim list.
#[cfg(target_os = "linux")]
pub fn program_name(pid: u32) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(comm.trim().to_owned()).filter(|c| !c.is_empty())
}

#[cfg(windows)]
pub fn program_name(pid: u32) -> Option<String> {
    exe_name(pid)
}

#[cfg(target_os = "macos")]
pub use self::macos::program_name;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn program_name(_pid: u32) -> Option<String> {
    None
}

/// Class and title of the open windows, from whichever desktop is running.
#[cfg(target_os = "linux")]
fn window_list() -> anyhow::Result<Vec<(String, String)>> {
    match desktop() {
        Some(Desktop::Hyprland) => hyprland::window_list(),
        Some(Desktop::Sway) => sway::window_list(),
        _ => kde::window_list(),
    }
}

#[cfg(windows)]
use self::windows::window_list;

#[cfg(target_os = "macos")]
use self::macos::window_list;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn window_list() -> anyhow::Result<Vec<(String, String)>> {
    Ok(Vec::new())
}

/// No focus source on this platform yet: per-app profiles stay inactive.
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn spawn(_controller: std::sync::mpsc::Sender<crate::controller::Msg>) {
    log::warn!("following the focused application is not supported on this platform yet");
}

/// Apps with an open window (window classes, `.exe` names on Windows), sorted, without the
/// OpenMasterHUB app itself: suggestions for a profile's `apps`.
pub fn open_apps() -> anyhow::Result<Vec<String>> {
    Ok(clean(window_list()?.into_iter().map(|(class, _)| class).collect()))
}

/// Open windows with their titles (`get_open_windows`), without the OpenMasterHUB app itself.
/// Front to back where the desktop says so, else in its own order.
pub fn open_windows() -> anyhow::Result<Vec<masterhub_core::ipc::WindowInfo>> {
    let mut windows = window_list()?;
    windows.retain(|(class, _)| !is_gui(class) && !class.is_empty());
    Ok(windows.into_iter().map(|(class, title)| masterhub_core::ipc::WindowInfo { class, title }).collect())
}

fn is_gui(class: &str) -> bool {
    class == masterhub_core::ipc::GUI_APP_ID || class.to_ascii_lowercase().starts_with("openmasterhub")
}

fn clean(mut classes: Vec<String>) -> Vec<String> {
    classes.retain(|c| !c.is_empty() && !is_gui(c));
    classes.sort();
    classes.dedup();
    classes
}

#[cfg(target_os = "linux")]
pub(crate) fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // "pid (comm) state ppid ...", where comm may itself contain parentheses.
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{exe_name, raise, spawn};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::{parent_pid, raise, spawn};

/// Focus the window of a process, or of its nearest ancestor that has one.
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn raise(_pid: u32, _title: Option<&str>) -> anyhow::Result<()> {
    anyhow::bail!("not supported on this platform")
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleans_the_app_list() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let got = super::clean(v(&["kitty", "", "firefox", "openmasterhub", "OpenMasterHUB.exe", "kitty", masterhub_core::ipc::GUI_APP_ID]));
        assert_eq!(got, v(&["firefox", "kitty"]));
    }

    /// With a second compositor running next to yours: names the one you sit at.
    /// `cargo test -p masterhubd -- --ignored --nocapture live_desktop`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn live_desktop() {
        println!("you sit at {:?}; Hyprland: {:?}, Sway: {:?}", super::desktop(), super::hyprland::found(), super::sway::found());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_parent_process() {
        assert_eq!(super::parent_pid(std::process::id()), Some(std::os::unix::process::parent_id()));
    }
}
