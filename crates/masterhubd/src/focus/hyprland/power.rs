//! Follow the compositor's monitor power state without imposing a second
//! idle timeout. Use the request socket directly, including on systemd starts.
use super::{Msg, Sender, instance_dir, request};
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(400);

fn all_off(reply: &str) -> Option<bool> {
    let monitors: Vec<serde_json::Value> = serde_json::from_str(reply).ok()?;
    let mut found = false;
    for monitor in monitors {
        if monitor.get("disabled").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        if monitor.get("dpmsStatus")?.as_bool()? {
            return Some(false);
        }
        found = true;
    }
    found.then_some(true)
}

fn wake(dir: &Path) -> bool {
    // Explicit enable only. A second input must never toggle a monitor off.
    for command in [r#"dispatch hl.dsp.dpms({ action = "enable" })"#, "dispatch dpms on"] {
        if request(dir, command).is_ok_and(|reply| reply.trim() == "ok") {
            return true;
        }
    }
    false
}

pub(crate) fn spawn(controller: Sender<Msg>, snapshot: std::sync::Arc<std::sync::Mutex<crate::controller::Snapshot>>) {
    std::thread::Builder::new()
        .name("hypr-dpms".into())
        .spawn(move || watch(controller, instance_dir, || snapshot.lock().unwrap().config.hyprland_dpms, POLL))
        .expect("spawn Hyprland power watcher");
}

fn watch(controller: Sender<Msg>, find: impl Fn() -> Option<std::path::PathBuf>, enabled: impl Fn() -> bool, poll: Duration) {
    let mut sleeping = false;
    let mut failures = 0;
    let (tx, rx) = sync_channel(1);
    loop {
        if !enabled() {
            if sleeping && controller.send(Msg::DisplaySleep(None)).is_err() {
                break;
            }
            sleeping = false;
            failures = 0;
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let dir = find();
        let state = dir.as_deref().and_then(|d| all_off(&request(d, "j/monitors").ok()?));
        // Tolerate a brief monitor reconfiguration. Restore the hub if
        // the compositor goes away instead of stranding it in the dark.
        let off = match state {
            Some(off) => {
                failures = 0;
                off
            }
            None => {
                failures = (failures + 1).min(3);
                sleeping && failures < 3
            }
        };
        if off != sleeping {
            sleeping = off;
            if controller.send(Msg::DisplaySleep(off.then(|| tx.clone()))).is_err() {
                break;
            }
        }
        let timeout = if dir.is_none() && !sleeping { Duration::from_secs(3) } else { poll };
        match rx.recv_timeout(timeout) {
            Ok(()) if sleeping => {
                if let Some(dir) = dir.as_deref()
                    && !wake(dir)
                {
                    log::warn!("Hyprland rejected monitor wake");
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_every_enabled_output_to_be_off() {
        assert_eq!(all_off(r#"[{"dpmsStatus":false},{"dpmsStatus":true}]"#), Some(false));
        assert_eq!(all_off(r#"[{"dpmsStatus":false},{"dpmsStatus":false}]"#), Some(true));
        assert_eq!(all_off(r#"[{"dpmsStatus":false},{"disabled":true,"dpmsStatus":true}]"#), Some(true));
        for invalid in ["[]", "error", "[{}]", r#"[{"disabled":true}]"#, r#"[{"dpmsStatus":"false"}]"#] {
            assert_eq!(all_off(invalid), None);
        }
    }

    #[test]
    fn monitor_cycle_handles_hub_wake_keyboard_wake_and_compositor_loss() {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("hub-monitor-{}", std::process::id()));
        // A run that failed may have left it behind under the same pid.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let listener = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let mock_dir = dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let watcher = std::thread::spawn(move || watch(tx, || Some(mock_dir.clone()), || true, Duration::from_millis(5)));
        let reply = |command: &str, reply: &str| {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0; 128];
            let n = s.read(&mut buf).unwrap();
            assert!(std::str::from_utf8(&buf[..n]).unwrap().contains(command));
            s.write_all(reply.as_bytes()).unwrap();
        };
        let sample = |on: bool| reply("j/monitors", &format!(r#"[{{"dpmsStatus":{on}}}]"#));
        let transition = || match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            Msg::DisplaySleep(wake) => wake,
            _ => panic!("unexpected message"),
        };
        sample(true);
        sample(false);
        let wake = transition().unwrap();
        // The next poll may already be in flight when the input arrives.
        wake.send(()).unwrap();
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0; 128];
        let n = sock.read(&mut buf).unwrap();
        if &buf[..n] == b"j/monitors" {
            sock.write_all(br#"[{"dpmsStatus":false}]"#).unwrap();
            drop(sock);
            reply("enable", "ok");
        } else {
            assert!(std::str::from_utf8(&buf[..n]).unwrap().contains("enable"));
            sock.write_all(b"ok").unwrap();
            drop(sock);
        }
        sample(true);
        assert!(transition().is_none());
        sample(false);
        assert!(transition().is_some());
        sample(true);
        assert!(transition().is_none());
        sample(false);
        assert!(transition().is_some());
        for _ in 0..3 {
            reply("j/monitors", "unavailable");
        }
        assert!(transition().is_none());
        drop(rx);
        sample(false);
        watcher.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wake_supports_lua_and_legacy_dispatchers() {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("hub-dpms-{}", std::process::id()));
        // A run that failed may have left it behind under the same pid.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let listener = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let mock = std::thread::spawn(move || {
            for (expected, reply) in [("enable", "ok"), ("enable", "unknown"), ("dpms on", "ok")] {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0; 128];
                let n = s.read(&mut buf).unwrap();
                assert!(std::str::from_utf8(&buf[..n]).unwrap().contains(expected));
                s.write_all(reply.as_bytes()).unwrap();
            }
        });
        assert!(wake(&dir));
        assert!(wake(&dir));
        mock.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
