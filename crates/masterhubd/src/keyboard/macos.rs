//! macOS keyboard through `CGEventPost`. Key names map to virtual key codes (`kVK_*` in HIToolbox
//! `Events.h`); media keys are system-defined events (`NX_KEYTYPE_*`) rather than key codes. Keys
//! a Mac keyboard has no code for (`print`, `scrolllock`, `pause`, `menu`, `f21`–`f24`, …) are
//! unknown here. Posting events needs the Accessibility permission.

use anyhow::{Result, bail};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation, CGPreflightPostEventAccess, CGRequestPostEventAccess};
use objc2_foundation::NSPoint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A virtual key code.
    Code(u16),
    /// A media key (`NX_KEYTYPE_*`), sent as a system-defined event.
    Media(u8),
}

pub fn key(name: &str) -> Option<Key> {
    let k = |code: u16| Some(Key::Code(code));
    let media = |t: u8| Some(Key::Media(t));
    let b = name.as_bytes();
    match name {
        _ if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) => k(ANSI[ANSI_KEYS.find(b[0] as char)?]),
        _ if name.starts_with('f') && name[1..].parse::<usize>().is_ok_and(|n| (1..=20).contains(&n)) => {
            k(FUNCTION[name[1..].parse::<usize>().ok()? - 1])
        }
        _ if name.starts_with("kp") && name.len() == 3 && b[2].is_ascii_digit() => k(KEYPAD[(b[2] - b'0') as usize]),
        "leftctrl" => k(0x3B),
        "rightctrl" => k(0x3E),
        "leftshift" => k(0x38),
        "rightshift" => k(0x3C),
        "leftalt" => k(0x3A),
        "rightalt" => k(0x3D),
        "leftmeta" => k(0x37),
        "rightmeta" => k(0x36),
        "esc" => k(0x35),
        "enter" => k(0x24),
        "kpenter" => k(0x4C),
        "tab" => k(0x30),
        "space" => k(0x31),
        "backspace" => k(0x33),
        "capslock" => k(0x39),
        // The Help key sits where Insert is on a PC keyboard.
        "insert" => k(0x72),
        "delete" => k(0x75),
        "home" => k(0x73),
        "end" => k(0x77),
        "pageup" => k(0x74),
        "pagedown" => k(0x79),
        "up" => k(0x7E),
        "down" => k(0x7D),
        "left" => k(0x7B),
        "right" => k(0x7C),
        "minus" => k(0x1B),
        "equal" => k(0x18),
        "leftbrace" => k(0x21),
        "rightbrace" => k(0x1E),
        "backslash" => k(0x2A),
        "semicolon" => k(0x29),
        "apostrophe" => k(0x27),
        "grave" => k(0x32),
        "comma" => k(0x2B),
        "dot" => k(0x2F),
        "slash" => k(0x2C),
        "kpplus" => k(0x45),
        "kpminus" => k(0x4E),
        "kpasterisk" => k(0x43),
        "kpslash" => k(0x4B),
        "kpdot" => k(0x41),
        "volumeup" => media(0),
        "volumedown" => media(1),
        "mute" => media(7),
        "playpause" => media(16),
        "nextsong" => media(17),
        "previoussong" => media(18),
        _ => None,
    }
}

/// `a`–`z` then `0`–`9`, indexing [`ANSI`].
const ANSI_KEYS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
const ANSI: [u16; 36] = [
    0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, // a–m
    0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06, // n–z
    0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19, // 0–9
];
/// F1–F20.
const FUNCTION: [u16; 20] = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A,
];
/// Keypad 0–9.
const KEYPAD: [u16; 10] = [0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5B, 0x5C];

pub struct Device;

impl Device {
    /// Checks the Accessibility permission, which `CGEventPost` needs; without it macOS drops the
    /// events silently. The first check shows the system prompt. macOS gives the permission to the
    /// responsible app (the terminal, or the OpenMasterHUB app), and a running process does not
    /// see it granted until restarted.
    pub fn new() -> Result<Self> {
        if !CGPreflightPostEventAccess() && !CGRequestPostEventAccess() {
            bail!(
                "macOS has not allowed masterhubd to send keys: in System Settings › Privacy & \
                 Security › Accessibility (Device Control and Data Access) turn on OpenMasterHUB, \
                 or the terminal it runs from, then restart masterhubd. After an update, remove \
                 the old entry first (docs/MACOS.md)"
            );
        }
        Ok(Self)
    }

    pub fn tap(&mut self, keys: &[Key], hold: std::time::Duration) -> Result<()> {
        // Modifier events alone do not set the flags of the keys after them, so each event
        // carries the modifiers held at that point.
        let mut flags = CGEventFlags::empty();
        for key in keys {
            flags |= modifier(*key);
            post(*key, true, flags)?;
        }
        if !hold.is_zero() {
            std::thread::sleep(hold);
        }
        for key in keys.iter().rev() {
            flags &= !modifier(*key);
            post(*key, false, flags)?;
        }
        Ok(())
    }
}

/// The flag a modifier key sets.
fn modifier(key: Key) -> CGEventFlags {
    match key {
        Key::Code(0x38 | 0x3C) => CGEventFlags::MaskShift,
        Key::Code(0x3B | 0x3E) => CGEventFlags::MaskControl,
        Key::Code(0x3A | 0x3D) => CGEventFlags::MaskAlternate,
        Key::Code(0x37 | 0x36) => CGEventFlags::MaskCommand,
        _ => CGEventFlags::empty(),
    }
}

fn post(key: Key, down: bool, flags: CGEventFlags) -> Result<()> {
    let event = match key {
        Key::Code(code) => {
            let Some(event) = CGEvent::new_keyboard_event(None, code, down) else { bail!("creating a key event") };
            CGEvent::set_flags(Some(&event), flags);
            event
        }
        Key::Media(kind) => {
            // NX_SYSDEFINED, subtype NX_SUBTYPE_AUX_CONTROL_BUTTONS: data1 is the key type in the
            // high 16 bits and the key state (0xA down, 0xB up) in the next byte.
            let state: isize = if down { 0xA } else { 0xB };
            let ns = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                NSEventType::SystemDefined,
                NSPoint::new(0.0, 0.0),
                NSEventModifierFlags((state as usize) << 8),
                0.0,
                0,
                None,
                8,
                (isize::from(kind) << 16) | (state << 8),
                -1,
            );
            let Some(event) = ns.and_then(|e| e.CGEvent()) else { bail!("creating a media key event") };
            event.into()
        }
    };
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Key, key};

    #[test]
    fn key_codes() {
        assert_eq!(key("a"), Some(Key::Code(0x00)));
        assert_eq!(key("z"), Some(Key::Code(0x06)));
        assert_eq!(key("0"), Some(Key::Code(0x1D)));
        assert_eq!(key("9"), Some(Key::Code(0x19)));
        assert_eq!(key("f1"), Some(Key::Code(0x7A)));
        assert_eq!(key("f20"), Some(Key::Code(0x5A)));
        assert_eq!(key("kp7"), Some(Key::Code(0x59)));
        assert_eq!(key("playpause"), Some(Key::Media(16)));
        assert_eq!(key("f21"), None);
        assert_eq!(key("print"), None);
    }
}
