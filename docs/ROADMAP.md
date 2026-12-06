# Roadmap

Platform order: **Linux → Windows → macOS** (macOS is under way). One GUI on every OS (Tauri + Svelte in `app/`),
one service (`masterhubd`) with a thin platform layer per OS. Linux behaviour must stay
identical while other platforms are added.

## Done

- **Linux** (0.1–0.2): every shipping module, profiles/pages/folders, live widgets,
  per-app profiles via Hyprland, Tauri app, AUR package.
- **Windows, phases W1, W3, W4** (0.3.0):
  - W1, service platform layer: hidapi (`hid/windows.rs`), `SendInput` (`keyboard/windows.rs`),
    per-app profiles by focused exe name (`focus/windows.rs`), `%APPDATA%\openmasterhub\config.toml`,
    `cmd /C` for `cmd` actions, CPU and RAM widgets.
  - W3: D-Bus replaced by a local socket / named pipe IPC (`masterhub-core/src/ipc.rs`), same
    Tauri app on both OSes.
  - W4: NSIS installer with the service bundled as a sidecar, per-user, HKCU Run autostart,
    built by CI and attached to the release.
  - Verified in a Windows 11 VM with the modules passed through (see `docs/PROTOCOL.md`, Windows).

- **Windows, W2 and the rest** (released by 2.1.0; not yet verified on hardware):
  - widgets: `volume` through Core Audio (`audio/windows.rs`), `now_playing` through SMTC with
    the thumbnail as cover art, `cpu_temp` and non-NVIDIA GPU widgets from
    LibreHardwareMonitor's (or OpenHardwareMonitor's) WMI namespace while it runs
    (`stats/windows.rs`).
  - built-in `volume = "+2" | "40" | "{value}"` and `mute = "toggle" | "on" | "off"` actions
    (Core Audio on Windows), used by the examples and the app.
  - volume and mute of other outputs, inputs, apps and `[[audio_group]]`s (issue 28), through
    the PulseAudio protocol on Linux (PulseAudio or `pipewire-pulse`, so no `wpctl` needed) and
    `ISimpleAudioVolume` per audio session on Windows. App levels set by a fader are given to
    apps that start later. Windows sessions are untested on hardware.
  - first run on Windows writes `examples/starter.toml`, which uses only built-in actions.
  - Claude Code status: the hook finds the `claude` process and the service drops sessions
    whose process exited, as on Linux.
  - the service log is capped at 1 MiB (one previous log kept).

- **Resume from suspend** (released by 2.1.0, issue 32): on Linux the service notices a resume
  (`CLOCK_BOOTTIME` vs `CLOCK_MONOTONIC`) and 2 s later reconnects every module, because the
  kernel may reset the keypad without disconnecting it. Not detected on Windows yet.

- **Claude Code session keys** (released by 2.1.0): `claude_session` widget and `session` action, a
  Claude profile in `examples/config.toml`. `[status] sort` (`urgent` by default, `changed`, `started`)
  and paging through more sessions than keys with the left roller (`sessions` action). Finished
  sessions you have checked (focused in the desktop app, or brought up from the hub) are faded,
  sorted last and leave the Base LED.
  Which physical roller reports as "left" is still unverified (see below). Bringing up terminal sessions on Windows
  (`SetForegroundWindow`) is untested.

## Next: finish Windows

1. **Verify on a real Windows PC** (the VM cannot do these):
   - the new widgets and volume actions above, with Spotify/a browser for now playing and
     LibreHardwareMonitor for temperatures; NVML GPU widgets on an NVIDIA card.
   - socket (slot) detection from `DEVPKEY_Device_LocationPaths`: needs the Base's internal
     Prolific hubs to be visible, which a VM hides. The app's picture of the hub depends on it.
   - installer + autostart + update over an existing install, and the starter config.
   - focus profiles for common exes (`msedge.exe`, `chrome.exe`, `Discord.exe`, games).
   - per-app and group volume (Discord, Spotify, a Steam game) and microphone volume.
   - Claude Code hooks through Git Bash with the full path from `docs/CLAUDE_CODE.md`.
2. **Code signing** for the installer (SmartScreen warns today). Needs a certificate decision
   from the maintainer: a paid OV/EV certificate or Azure Trusted Signing. Then sign in
   `build-windows.yml`.

## macOS (in progress)

Landed in #57 to #60 (build baseline, HID and IPC, keyboard/focus/audio, GPU and temperature
widgets). CI runs clippy and the tests on Apple silicon, and clippy on the Intel target.
`docs/PROTOCOL.md` has what was checked on a Mac mini.

- Done in the service:
  - HID through hidapi (IOKit), socket detection from `LocationID`, no Input Monitoring needed
    (`hid/macos.rs`, `hid/hidapi.rs`).
  - Key injection with `CGEventPost`, which needs the Accessibility permission
    (`keyboard/macos.rs`).
  - Focus: the frontmost app's bundle id (`focus/macos.rs`).
  - Audio: output and input volume and mute through CoreAudio (`audio/macos.rs`). Per-app
    volume needs a virtual audio driver, so it is left out.
  - Widgets: CPU, RAM, GPU load, and CPU and GPU temperature from the SMC (`stats/macos.rs`).
  - Config in `~/Library/Application Support/openmasterhub/`, socket in the user temp directory,
    starter config on first run.
- To do:
  - The roller sends no input reports on macOS; the next step is a USB capture
    (`docs/PROTOCOL.md`).
  - Now playing: `MediaRemote` only answers Apple's apps since macOS 15.4, so it stays
    unavailable unless another source turns up.
  - Packaging: Tauri `.app`/`.dmg`, notarisation, a LaunchAgent for the service (the app starts
    `masterhubd` from next to itself when it is not running, but nothing starts it at login), and
    the autostart switches in Settings › Service.
  - Claude Code session keys and the Claude Desktop integration have macOS code paths but are
    unchecked on a Mac; game modes are not ported.

## Anytime

- Action library: media controls without `playerctl`, OBS (websocket).
- Focus tracking beyond Hyprland and KDE on Linux: GNOME (extension), Sway (IPC).
- Base tilt sensor: input `0x2B` is sent only on some changes and never while the Base lies flat,
  and feature `0x35` is empty, so `auto` stays landscape until a report arrives. Still to confirm:
  which edge down gives `1` (issue 13 reports it may be inverted).
- Confirm which physical roller is "left" when the roller module is rotated.
