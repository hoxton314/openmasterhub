# OpenMasterHUB on macOS

Apple silicon (arm64) only for now, macOS 11 or later. Verified on a Mac mini (M1) with macOS 27
and a real MasterHUB (Base, keypad, dial, knobs, roller).

## Install

1. Download `OpenMasterHUB_<version>_aarch64.dmg` from the
   [latest release](https://github.com/hoxton314/openmasterhub/releases/latest), open it and drag
   **OpenMasterHUB** to **Applications**.
2. Quit the vendor MasterHUB app if it is installed; the two fight over the modules.
3. Open OpenMasterHUB. The first time, macOS refuses (see [Unsigned builds](#unsigned-builds)).
4. The app starts the service (`masterhubd`, bundled inside the app) and asks for
   [Accessibility](#permissions).

The service writes a starter config on first run.

| What | Where |
| --- | --- |
| Config | `~/Library/Application Support/openmasterhub/config.toml` |
| Service state | `~/Library/Application Support/openmasterhub/state.json` |
| Service log | `~/Library/Logs/openmasterhub/masterhubd.log` (when started by the app or at login; 1 MiB cap, one old log kept) |
| IPC socket | `$TMPDIR/openmasterhub.sock` (the per-user temp folder, `getconf DARWIN_USER_TEMP_DIR`) |
| Autostart | `~/Library/LaunchAgents/org.openmasterhub.{masterhubd,app}.plist` |

## Unsigned builds

The app has no Apple Developer ID signature or notarisation yet; it is only signed ad hoc. When a
downloaded copy is opened, macOS says it cannot verify the app. Either:

- **System Settings › Privacy & Security**: after the first refusal, scroll down to the message
  about OpenMasterHUB and click **Open Anyway**. (On macOS 14 and older, right-click the app ›
  **Open** also works.)
- or remove the download quarantine in Terminal:

  ```sh
  xattr -dr com.apple.quarantine /Applications/OpenMasterHUB.app
  ```

## Permissions

| Permission | Needed for | Without it |
| --- | --- | --- |
| **Accessibility** | `keys` actions, media keys (play/pause, next, previous, mute, volume keys) | the service logs "macOS has not allowed masterhubd to send keys" and drops the key; everything else works |
| Screen Recording (optional) | window titles in focus rules and the rule editor | rules match the app (bundle id, `com.spotify.client`) but not the title |
| Input Monitoring | not needed: the modules are Consumer Control devices with vendor reports | |

Volume and mute (CoreAudio), widgets, screens, LEDs and focus by app need no permission.

On macOS 27 the Accessibility list is called **Device Control and Data Access**; it is under
System Settings › Privacy & Security. This opens it:
`open "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"`.

### How Accessibility is granted

macOS gives the permission to an **app**, not to a background program, and it never shows a
prompt to a program without a window. So:

- **Installed app.** The app asks at start. macOS adds **OpenMasterHUB** to the list, often
  switched **off** and without a visible prompt. Switch it on, then quit and reopen the app (or
  Settings › Service › Restart service): a running service does not see a new grant.
  The grant covers the service whether the app started it or the LaunchAgent did at login,
  because the service lives inside the app bundle.
- **`masterhubd` run from a terminal** (development). The permission belongs to the terminal app
  (Terminal, iTerm, …). Switch that on and restart `masterhubd`.

### After an update or a rebuild the keys stop working

Unsigned builds are identified by the exact binary, so a new version is a different app to
macOS. The old **OpenMasterHUB** entry stays in the list, switched on, but no longer applies, and
macOS asks nothing. To fix it:

1. System Settings › Privacy & Security › Accessibility (Device Control and Data Access): select
   **OpenMasterHUB** and click **−** to remove it.
2. Quit and reopen OpenMasterHUB. The entry comes back, switched off.
3. Switch it on, then quit and reopen OpenMasterHUB again.

Developer ID signing would make grants survive updates (see [Signing](#signing-and-notarisation)).

## What works

- Keypad, dial, knobs and Base: screens, input, LEDs. Socket positions come from the USB
  location ID, so the app draws modules where they sit.
- Keys and media keys through `CGEventPost` (Accessibility).
- Per-app profiles by the frontmost app's bundle id (`com.apple.Terminal`); window titles need
  Screen Recording.
- Volume and mute of the default or a named output and input device (CoreAudio).
- Widgets: clock, CPU, RAM, GPU load, CPU temperature (SMC, an average of the core sensors),
  volume.
- Autostart through LaunchAgents (Settings › Service). They are read at the next login.

## Known limits

- **Roller**: sends no input on macOS, although it connects. The same module works on Linux;
  see `docs/PROTOCOL.md`, macOS.
- **Per-app volume** and `[[audio_group]]`s: macOS needs a virtual audio driver for that, so app
  targets fail with a clear error.
- **Now playing**: no source. `MediaRemote` is private and, since macOS 15.4, only answers
  Apple's apps.
- **GPU temperature**: some Macs (the M1 Mac mini) report no GPU sensor through the SMC.
- **Keys with no Mac equivalent** (`print`, `scrolllock`, `pause`, `menu`, `numlock`,
  `f21`–`f24`, mail/www/calc) are unknown key names.
- **Game modes** (`masterhub-games`) are not bundled on macOS.
- **Intel Macs**: no build. The code compiles for `x86_64-apple-darwin` (CI runs clippy), but
  nothing is tested.

## Hardware notes

- The service opens the modules **exclusively** (hidapi's default on macOS). Shared access let
  macOS's HID driver wedge the keypad and dial until a replug.
- Moving modules between sockets while the hub is powered can leave the dial ignoring software
  mode; unplug and replug the MasterHUB.

## Building

```sh
cargo build --release --locked -p masterhubd
cp target/release/masterhubd app/src-tauri/binaries/masterhubd-aarch64-apple-darwin
cd app && npm ci && CI=true npx tauri build --bundles app,dmg -- --locked
```

The `.app` and `.dmg` land in `target/release/bundle/`. `CI=true` skips the Finder window
styling of the DMG, which needs Automation permission for the terminal and times out without
it. CI builds the same with `.github/workflows/build-macos.yml` (Actions › Build macOS app ›
Run workflow).

## Signing and notarisation

Not enabled: it needs an Apple Developer ID (paid account). When there is one, add these
repository secrets and remove `"signingIdentity": "-"` from `app/src-tauri/tauri.macos.conf.json`;
`tauri build` then signs and notarises:

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | the Developer ID Application certificate, `.p12` as base64 |
| `APPLE_CERTIFICATE_PASSWORD` | its password |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | notarisation (an app-specific password) |

`build-macos.yml` passes them through when they exist.
