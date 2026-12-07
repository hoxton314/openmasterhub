# OpenMasterHUB — notes for agents

Open-source driver, service and app for the Cooler Master MasterHUB. Read `README.md` for the
layout, `CONTRIBUTING.md` for how to add a widget or template, `docs/ROADMAP.md` for what to do
next, `docs/PROTOCOL.md` for the wire protocol (verified on hardware), `docs/HARDWARE.md` for open hardware
questions (the "DisplayPort" port, chaining Bases, custom modules) and `docs/RELEASING.md` for
releases. `docs/protocol-*.md` and `docs/app-architecture.md` describe the *vendor's* SDK and app,
decompiled; their file names (`hub_daemon/main.js`, ...) are not in this repo.

## Hardware rules

- **Never send hardware mode** (`03 3A 00` keypad, `03 49 00` dial), not even in tests. The
  firmware then ignores software mode until the MasterHUB is unplugged and replugged.
- If the keypad or dial looks dead (logo animation still running, empty GET `0x03` after the
  software-mode SET), ask for a replug before debugging anything else.
- The vendor **MasterHUB** app must not run at the same time as `masterhubd`; it fights over the
  devices and can leave modules in hardware mode.
- Keep real device serial numbers out of committed files, docs and test fixtures.
- Never commit anything from a game (icons, fonts, textures, screenshots) or a font/icon set
  under a paid licence: game modes read artwork from the user's install (`docs/GAME_MODES.md`).
- The keypad is 5×3 keys of 72×72 px (indices row-major); the dial screen is 240×240.

## Building

```sh
cargo clippy --locked --all-targets -- -D warnings   # CI runs this on Linux, Windows and macOS
cargo test --locked
cargo run -p masterhubd -- --list                     # list connected modules
cargo run -p masterhubd -- --config path.toml --check # validate a config
cd app && npm ci && npx tauri dev                     # the app against a running masterhubd
cd app && npm run dev                                 # UI only, in a browser with a mock hub
```

The app crate is `openmasterhub-app`. `tauri-build` requires the sidecar file
`app/src-tauri/binaries/masterhubd-<host-triple>[.exe]` (and, on Windows, `masterhub-games-…`)
to exist; for clippy/dev empty files are enough (CI touches them), for an installer copy the
real binaries there.

### macOS

- Rust stable and Node 22. CI runs clippy and the tests on Apple silicon, and clippy on the Intel target.
- Config: `~/Library/Application Support/openmasterhub/config.toml`. The socket is
  `openmasterhub.sock` in the user's private temp directory (`confstr`), not `$TMPDIR`.
- Keys need the Accessibility permission for the process that runs `masterhubd`; window titles
  need Screen Recording. The modules are opened exclusively (hidapi's default); shared access
  can leave the keypad and dial stuck (`docs/PROTOCOL.md`).
- No installer, LaunchAgent or autostart yet; `now_playing` and per-app volume are unavailable.
- For `tauri-build` the placeholder is `binaries/masterhubd-aarch64-apple-darwin` (or
  `x86_64-apple-darwin`).

### Windows

- Rust stable (MSVC toolchain), Node 22, WebView2 (preinstalled on Windows 11).
- Config: `%APPDATA%\openmasterhub\config.toml`. `cmd` actions run through `cmd /C`.
- The installed service autostarts from HKCU Run; end `masterhubd.exe` in Task Manager
  before running a dev build, so two services do not drive the modules at once.
- Installer without a release: Actions → *Build Windows installer* → Run workflow.

### macOS

- Apple silicon only (`aarch64-apple-darwin`); CI also runs clippy for `x86_64-apple-darwin`.
  User docs, permissions and limits: `docs/MACOS.md`.
- Config: `~/Library/Application Support/openmasterhub/config.toml`; log (when not started from
  a terminal): `~/Library/Logs/openmasterhub/masterhubd.log`; socket in `$TMPDIR`.
- Keep hidapi's **exclusive** open (no `macos-shared-device` feature): shared access wedges the
  keypad and dial until a replug. The roller sends no input on macOS (open issue).
- Key actions need **Accessibility**, which macOS grants to the responsible *app*: Terminal (or
  your terminal) when you run `masterhubd` from a shell, OpenMasterHUB when the app or its
  LaunchAgent starts it. A running process does not see a new grant until restarted, and a
  rebuilt unsigned app is a new app: remove the stale OpenMasterHUB entry, reopen the app, switch
  the new entry on, reopen again. On macOS 27 the list is called *Device Control and Data Access*.
- Bundle locally with `CI=true npx tauri build --bundles app,dmg` after copying the release
  `masterhubd` to `app/src-tauri/binaries/masterhubd-aarch64-apple-darwin`; without `CI=true`
  the DMG step waits on Finder (Automation permission) and times out.
- Quit the app (and `launchctl bootout gui/$(id -u)/org.openmasterhub.masterhubd` if autostart
  loaded it) before running a dev build, so two services do not drive the modules at once.

## Conventions

- Platform code lives behind `cfg` in `crates/masterhubd/src/{hid,keyboard,focus,audio}/{linux,windows,macos}.rs`
  (`hid/hidapi.rs` is shared by Windows and macOS), `stats/{windows,macos}.rs` and small `#[cfg(windows)]` functions (`stats.rs`, `actions.rs`,
  `claude.rs`). Keep Linux behaviour unchanged. The local `mod windows` shadows the `windows`
  crate, so import it as `self::windows`.
- Match the existing style: short doc comments, `anyhow` errors, `log` for diagnostics.
- Library templates are JSON in `library/templates/` (rules: `library/README.md`, checks:
  `app/src/lib/templates/validate.ts`). The app bundles them and syncs newer ones from the
  `library-index` branch, which `.github/workflows/library.yml` publishes; never edit that branch.
- PRs go to `main`; the maintainer merges. Releases are tag-driven with a manual approval gate.
