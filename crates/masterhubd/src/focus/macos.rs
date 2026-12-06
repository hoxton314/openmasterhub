//! Polls the frontmost app and reports its bundle id (`com.obsproject.obs-studio`) when it
//! changes. The front window comes from the window server's on-screen list (front to back), not
//! from `NSWorkspace`, whose `frontmostApplication` goes stale without an AppKit run loop.
//! Window titles need the Screen Recording permission; without it they are empty.

use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use anyhow::{Result, bail};
use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication};
use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID, kCGWindowLayer, kCGWindowName, kCGWindowOwnerPID,
};

use crate::controller::Msg;

pub fn spawn(controller: Sender<Msg>) {
    thread::Builder::new()
        .name("focus".into())
        .spawn(move || {
            let mut last: Option<String> = None;
            loop {
                let current = windows().into_iter().next().and_then(|(pid, _)| app_id(pid));
                if current.is_some() && current != last {
                    if controller.send(Msg::ActiveApp(current.clone().unwrap_or_default())).is_err() {
                        return;
                    }
                    last = current;
                }
                thread::sleep(Duration::from_millis(250));
            }
        })
        .expect("spawn focus thread");
    log::info!("following the focused application");
}

/// Bundle id (or name) and title of the on-screen app windows, front to back.
pub fn window_list() -> Result<Vec<(String, String)>> {
    Ok(windows().into_iter().filter_map(|(pid, title)| Some((app_id(pid)?, title))).collect())
}

/// Owner pid and title of the on-screen windows in the normal layer, front to back.
fn windows() -> Vec<(u32, String)> {
    let option = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(option, kCGNullWindowID) else { return Vec::new() };
    // SAFETY: the window list is documented as an array of dictionaries with string keys.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> = unsafe { CFRetained::cast_unchecked(list) };
    // SAFETY: the keys are constants of the CoreGraphics framework.
    let (layer, owner, name) = unsafe { (kCGWindowLayer, kCGWindowOwnerPID, kCGWindowName) };
    let number = |w: &CFDictionary<CFString, CFType>, key: &CFString| w.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
    (0..list.len())
        .filter_map(|i| list.get(i))
        .filter(|w| number(w, layer) == Some(0))
        .filter_map(|w| {
            let pid = u32::try_from(number(&w, owner)?).ok()?;
            let title = w.get(name).and_then(|t| t.downcast::<CFString>().ok()).map(|t| t.to_string()).unwrap_or_default();
            Some((pid, title))
        })
        .collect()
}

/// An app's bundle id, else its name (command-line programs have no bundle).
fn app_id(pid: u32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid as libc::pid_t);
    app.as_ref()
        .and_then(|a| a.bundleIdentifier())
        .or_else(|| app.as_ref().and_then(|a| a.localizedName()))
        .map(|s| s.to_string())
        .or_else(|| program_name(pid))
}

/// Bring the app of a process, or of its nearest ancestor that is an app, to the front. A Claude
/// Code session's pid is a CLI process; its terminal is an ancestor.
pub fn raise(pid: u32, _title: Option<&str>) -> Result<()> {
    let mut p = pid;
    for _ in 0..16 {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(p as libc::pid_t)
            && app.activationPolicy() == NSApplicationActivationPolicy::Regular
        {
            if app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows) {
                return Ok(());
            }
            bail!("macOS refused to bring process {p} to the front");
        }
        match parent_pid(p) {
            Some(parent) if parent > 1 && parent != p => p = parent,
            _ => break,
        }
    }
    bail!("no app window for process {pid}")
}

/// Name of a running program (`proc_name`, at most 32 bytes).
pub fn program_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 64];
    // SAFETY: `buf` is valid for its length; proc_name returns the bytes written.
    let n = unsafe { libc::proc_name(pid as libc::c_int, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned()).filter(|s| !s.is_empty())
}

/// Parent of a process (`proc_pidinfo`).
pub fn parent_pid(pid: u32) -> Option<u32> {
    // SAFETY: the out-struct is plain data and its size is passed.
    let info = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let n = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        (n == size).then_some(info)?
    };
    Some(info.pbi_ppid)
}

#[cfg(test)]
mod tests {
    #[test]
    fn own_process() {
        let me = std::process::id();
        assert_eq!(super::parent_pid(me), Some(std::os::unix::process::parent_id()));
        assert!(super::program_name(me).is_some_and(|n| n.starts_with("masterhubd")));
    }
}

