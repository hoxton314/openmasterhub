//! `media` actions: commands for a media player. Linux: MPRIS over the D-Bus session bus, sent
//! to the player directly on a thread of their own, so they need no `playerctl` and no
//! compositor binding for the media keys, and a frozen player never holds up other actions.
//! Windows and macOS: the media key, so only `playpause`, `next` and `prev` (and `stop` on
//! Windows) work there, and `player` is ignored.

use masterhub_core::config::MediaAction;

use crate::keyboard::Keyboard;

#[cfg(target_os = "linux")]
mod linux;

/// Run a `media` action: on Linux queued for the media thread, elsewhere sent as a media key.
pub fn run(action: MediaAction, keyboard: &mut Keyboard) {
    #[cfg(target_os = "linux")]
    {
        let _ = keyboard;
        linux::send(action);
    }
    #[cfg(not(target_os = "linux"))]
    if let Err(e) = keys::send(&action, keyboard) {
        log::error!("media {action:?}: {e:#}");
    }
}

#[cfg(not(target_os = "linux"))]
mod keys {
    use anyhow::{Result, bail};
    use masterhub_core::config::{MediaAction, MediaCommand};

    use crate::keyboard::Keyboard;

    /// Send a `media` action as a media key.
    pub fn send(action: &MediaAction, keyboard: &mut Keyboard) -> Result<()> {
        if action.player.is_some() {
            log::warn!("media: `player` works on Linux only; sending the media key");
        }
        let key = match action.command {
            MediaCommand::Playpause => "playpause",
            MediaCommand::Next => "nextsong",
            MediaCommand::Prev => "previoussong",
            #[cfg(windows)]
            MediaCommand::Stop => "stopcd",
            #[cfg(not(windows))]
            MediaCommand::Stop => bail!("media {:?} works on Linux and Windows only", action.command),
            MediaCommand::Play | MediaCommand::Pause => bail!("media {:?} works on Linux only; use playpause", action.command),
        };
        keyboard.send(key)
    }
}
