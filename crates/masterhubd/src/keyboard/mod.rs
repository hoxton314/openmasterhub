//! Virtual keyboard for `keys` actions. Key names are the same on every OS: the Linux
//! `input-event-codes.h` names without `KEY_`, lower-case (`a`, `f13`, `leftctrl`, `playpause`,
//! `volumeup`, …), plus the aliases below.

use anyhow::{Result, bail};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

/// Sends key combinations; the OS device is created on first use.
pub struct Keyboard {
    device: Option<imp::Device>,
}

impl Keyboard {
    pub fn new() -> Self {
        Self { device: None }
    }

    /// Press the keys of `combo` in order, then release them in reverse. `combo@ms` holds
    /// them that long first (games that act on a held key, e.g. `"o@700"`).
    pub fn send(&mut self, combo: &str) -> Result<()> {
        let (keys, hold) = parse_hold(combo)?;
        if cfg!(target_os = "linux") && switches_vt(combo) {
            bail!("not sent: Ctrl+Alt+F1..F12 switches the virtual terminal on Linux and can take down the desktop session; pick another shortcut");
        }
        if self.device.is_none() {
            self.device = Some(imp::Device::new()?);
        }
        self.device.as_mut().expect("just created").tap(&keys, hold)
    }
}

/// Ctrl+Alt+F1..F12: the kernel (and compositors) switch to another virtual terminal, which
/// leaves the graphical session and can crash it, whatever else is held.
fn switches_vt(combo: &str) -> bool {
    let Ok((keys, _)) = masterhub_core::config::split_hold(combo) else { return false };
    let names: Vec<String> = keys.split('+').map(canonical).collect();
    let has = |a: &str, b: &str| names.iter().any(|n| n == a || n == b);
    let fkey = names.iter().any(|n| n.strip_prefix('f').and_then(|d| d.parse::<u8>().ok()).is_some_and(|d| (1..=12).contains(&d)));
    has("leftctrl", "rightctrl") && has("leftalt", "rightalt") && fkey
}

/// Check a combination without sending it (config validation).
pub fn validate(combo: &str) -> Result<()> {
    parse_hold(combo).map(|_| ())
}

/// `combo` or `combo@ms` (the hold limit is [`masterhub_core::config::MAX_HOLD_MS`]).
fn parse_hold(combo: &str) -> Result<(Vec<imp::Key>, std::time::Duration)> {
    let (keys, ms) = masterhub_core::config::split_hold(combo)?;
    Ok((parse(keys)?, std::time::Duration::from_millis(ms)))
}

fn parse(combo: &str) -> Result<Vec<imp::Key>> {
    let mut keys = Vec::new();
    for part in combo.split('+') {
        for name in expand(&canonical(part)) {
            keys.push(imp::key(name).ok_or_else(|| anyhow::anyhow!("unknown key {part:?} in {combo:?}"))?);
        }
    }
    if keys.is_empty() {
        bail!("empty key combination");
    }
    Ok(keys)
}

/// Lower-case and resolve aliases to the canonical key name.
fn canonical(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "ctrl" | "control" => "leftctrl",
        "shift" => "leftshift",
        "alt" => "leftalt",
        "altgr" => "rightalt",
        "super" | "meta" | "win" | "cmd" => "leftmeta",
        "return" => "enter",
        "del" => "delete",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "escape" => "esc",
        // The key recorder and Windows say PrintScreen; evdev calls it SysRq.
        "printscreen" | "prtsc" | "prtscr" | "prtscn" => "sysrq",
        other => other,
    }
    .to_owned()
}

/// Keys a canonical name stands for on this OS: itself, except where the OS has no such key.
fn expand(name: &str) -> Vec<&str> {
    match name {
        // Macs have no Print Screen key: ⌘⇧3 takes a screenshot of the whole screen.
        "sysrq" if cfg!(target_os = "macos") => vec!["leftmeta", "leftshift", "3"],
        n => vec![n],
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn vt_switch_combos_are_recognised() {
        for c in ["ctrl+alt+f9", "Alt+Ctrl+F1", "ctrl+alt+shift+f12", "rightctrl+rightalt+f2@200"] {
            assert!(switches_vt(c), "{c}");
        }
        for c in ["ctrl+alt+f13", "ctrl+f9", "alt+f4", "ctrl+alt+t", "ctrl+alt+delete"] {
            assert!(!switches_vt(c), "{c}");
        }
    }

    use super::*;

    #[test]
    fn holds() {
        assert!(validate("o@700").is_ok());
        assert!(validate("ctrl+shift+m").is_ok());
        assert!(validate("o@x").is_err());
        assert!(validate("o@99999").is_err());
    }

    #[test]
    fn aliases() {
        assert_eq!(canonical(" Ctrl"), "leftctrl");
        assert_eq!(canonical("WIN"), "leftmeta");
        assert_eq!(canonical("playpause"), "playpause");
        assert_eq!(canonical("PrintScreen"), "sysrq");
        assert_eq!(canonical("prtsc"), "sysrq");
        assert_eq!(parse("printscreen").unwrap().len(), if cfg!(target_os = "macos") { 3 } else { 1 });
        assert!(parse("shift+sysrq").is_ok());
    }

    #[test]
    fn combos() {
        assert_eq!(parse("ctrl+Shift+m").unwrap().len(), 3);
        assert!(parse("playpause").is_ok());
        assert!(parse("super+f13").is_ok());
        assert!(parse("ctrl+nosuchkey").is_err());
        assert!(parse("").is_err());
    }
}
