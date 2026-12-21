# Roadmap

Platform order: **Linux → Windows → macOS**. One GUI on every OS (Tauri + Svelte in `app/`),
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
  kernel may reset the keypad without disconnecting it. On Windows (issue 120: the dial and roller
  stay connected but drop back to the boot animation) the same comes from the interrupt time vs
  the unbiased interrupt time, plus a suspend/resume notification for Modern Standby. Not
  detected on macOS yet.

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

## macOS (unreleased, phases M1–M5)

Apple silicon only; verified on a Mac mini (M1, macOS 27) with a real MasterHUB. User docs:
`docs/MACOS.md`.

- M1: builds, clippy and tests on macOS; CI job (`macos-latest`, plus clippy for Intel).
- M2: hidapi (IOKit, exclusive open), socket positions from the USB location ID, IPC socket in
  `$TMPDIR`, config in `~/Library/Application Support/openmasterhub`. No Input Monitoring needed.
- M3: keys and media keys through `CGEventPost` (Accessibility), focus by bundle id from the
  window server list, CoreAudio volume and mute for outputs and inputs.
- M4: GPU load (IOAccelerator) and CPU/GPU temperature (SMC) widgets.
- M5: `.app`/`.dmg` with the bundled service (ad hoc signed), LaunchAgent autostart, log in
  `~/Library/Logs/openmasterhub`, Accessibility in the first-run checks, `build-macos.yml`,
  DMG in the release.

Still open:
- **Roller** sends no input on macOS (works on Linux); next step is a USB capture. See
  `docs/PROTOCOL.md`, macOS.
- **Developer ID signing and notarisation**: needs a paid Apple account (maintainer decision).
  Also makes the Accessibility grant survive updates. Prepared in `build-macos.yml`.
- Game modes (`masterhub-games`) are not bundled on macOS; most supported games are
  Windows-first.
- Now playing (`MediaRemote` is closed to other apps since macOS 15.4), per-app volume (needs a
  virtual audio driver), GPU temperature on Macs whose SMC has no GPU sensor.
- Intel build, if anyone asks.
- Claude Code session keys and the Claude Desktop integration have macOS code paths but are
  unchecked on a Mac.

## hox-commander (unreleased)

`docs/HOXC.md`: hoxc sessions on keys and the dial, prompts on the keypad (opt-out), Base light,
usage and machine widgets, `hoxc` actions, and no double keys for Claude Code sessions hoxc runs.
Tested on Linux against a real hub (read-only) and in unit tests; prompts answered from the
keypad, Windows and macOS are not tried on hardware yet.

## Anytime

- Action library: move the media templates (`desktop-media`, `desktop-fallback`, `control-media-dial`)
  from media keys to `media` actions, with `min_app` set to the release that adds them.
- Focus tracking beyond Hyprland, Sway and KDE on Linux: GNOME (extension).
- Confirm which physical roller is "left" when the roller module is rotated.
- Several Bases: supported (modules grouped by Base, every Base in the app, `[[profile.module]]`
  for a module's own controls and lights, Base colour per Base included, tilt sensor and
  orientation per Base with `[[base]]`, and each keypad’s own page or folder in `HubState.module_pages`).
- What the Base's "DisplayPort" USB-C ports are for: a plan (continuity map, PD sniffing,
  teardown) and what was tested so far are in `docs/HARDWARE.md`.
