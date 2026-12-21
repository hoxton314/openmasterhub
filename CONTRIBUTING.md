# Contributing

Pull requests go to `main`; the maintainer reviews and merges them. You do not need to know
Rust to help: templates are JSON, and a coding agent can do most of a first widget (see
[Using a coding agent](#using-a-coding-agent)).

## Where to start

| I want to... | Go to |
|---|---|
| share a profile for an app, a setup or a control | [Add a library template](#add-a-library-template), no code |
| show another live value on a key or the dial | [Add a stat widget](#add-a-stat-widget) |
| support my OS better (focus, audio, keys, sensors) | the `cfg` files named under [Layout](#layout) |
| fix or add something in the app | `app/src/` (Svelte) |

**A Linux-only first pull request is fine** for anything platform-specific, such as a widget that
reads a Linux sensor. Say so in the description and leave the other systems returning `None`;
someone on Windows or macOS can fill them in later.

## Layout

| Path | What is in it |
|---|---|
| `crates/masterhub-proto/` | the USB protocol: encoding commands, decoding input. No I/O |
| `crates/masterhub-core/` | the config file model (`config.rs`), drawing keys and dial faces (`render.rs`), the IPC between service and app |
| `crates/masterhubd/` | the background service. `controller.rs` is the brain; `stats.rs` the live widgets; `hid/`, `keyboard/`, `focus/`, `audio/` have one file per OS (`linux.rs`, `windows.rs`, `macos.rs`) |
| `crates/masterhub-games*/` | opt-in game modes ([`docs/GAME_MODES.md`](docs/GAME_MODES.md)) |
| `app/` | the desktop app: Svelte in `app/src/`, the Tauri shell in `app/src-tauri/` |
| `library/` | community templates, see [`library/README.md`](library/README.md) |
| `examples/` | `config.toml` lists every option, `starter.toml` is the first-run config on Windows and macOS |
| `docs/` | [`PROTOCOL.md`](docs/PROTOCOL.md) is what was verified on the hardware; [`ROADMAP.md`](docs/ROADMAP.md) what is planned |

`docs/protocol-*.md` and `docs/app-architecture.md` are notes on the **vendor's** app and SDK
(decompiled). File names in them, like `hub_daemon/main.js`, are not in this repository.

## Build and test

You need Rust (stable), and Node 22 for the app.

```sh
cargo run -p masterhubd -- --list      # the modules it finds (no hardware needed to build)
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cd app && npm ci && npm run check && npm test
cd app && npm run dev                  # the UI alone in a browser, with a sample hub
```

CI runs clippy and the tests on Linux, Windows and macOS. To build the app itself
with `npx tauri dev`, the service sidecar file must exist, even empty:
`app/src-tauri/binaries/masterhubd-<host-triple>` (`.exe` on Windows). `CLAUDE.md` has the
details and the per-OS notes. Without a MasterHUB you can still work on the UI, templates, config
and rendering.

### Display regression tests

Run `cargo test --locked -p masterhub-core display_pixels` to check the 72×72 keys and
240×240 dial without hardware or a simulator. The normal test suite includes this check.
It compares every RGB pixel from `Renderer::render_rgb` before rotation and JPEG encoding
with the PNGs in `crates/masterhub-core/tests/display/`. The test embeds the repository's
[Chakra Petch Bold](crates/masterhub-games-render/fonts/CREDITS.md) (SIL OFL 1.1)
so installed fonts and `PREVIEW_FONT` have no effect.

For each failure, open `target/display-regressions/<case>-actual.png` beside the baseline.
For matching dimensions, `<case>-diff.png` highlights changed pixels in magenta.
Check the cases named in the latest failure because older artifacts may remain.

After an intentional rendering change, review the differences first. To regenerate
all seven baselines from the repository root and then verify them, run in a POSIX shell

```sh
OMH_REFRESH_DISPLAY=1 cargo test --locked -p masterhub-core display_pixels
cargo test --locked -p masterhub-core display_pixels
git status --short crates/masterhub-core/tests/display
```

Inspect the updated PNGs and commit only intended changes alongside the renderer edit.

## Add a stat widget

A widget is a live value drawn on a key or the dial, such as `ram_usage`. The easiest one to
copy is `ram_usage`: search for `RamUsage` and `ram_usage` and follow it.

1. `crates/masterhub-core/src/config.rs`: add a variant to `enum Widget`, to `Widget::ALL` (and
   its array length) and to `title()`. The TOML name is the snake_case of the variant.
2. `crates/masterhubd/src/stats.rs`: in the big `match` that builds each widget, call a new
   function that returns `Option<f32>` (`None` when the value is not available). `ram_usage`
   has one small function per OS, `#[cfg(target_os = "linux")]` and so on. Windows and macOS
   code is in `stats/windows.rs` and `stats/macos.rs`.
3. The app and the agent interface list widgets too: `app/src/lib/types.ts`,
   `app/src/components/inspector/widgets.ts` and the `"enum"` in
   `crates/masterhubd/src/mcp/tools.rs`.
4. Mention it in the widget list at the top of `examples/config.toml` and, if it needs a
   permission or extra software, in the README.
5. Run the checks above, then `masterhubd --config examples/config.toml --check`.

## Add a library template

Build the profile in the app, **Profile settings → Save as template**, copy the file to
`library/templates/<id>.json` and run `cd app && npx vitest run src/lib/templates`. The format,
the rules (no images, reviewable commands) and the pull request template are in
[`library/README.md`](library/README.md). A merged template reaches every user within about an
hour, without an app release, with your name on it.

## Using a coding agent

Agents like Claude Code read `CLAUDE.md` in the repository root on their own; it holds the
hardware rules and the build commands. A prompt that works for a first widget:

> Read CLAUDE.md and CONTRIBUTING.md. Add a `<name>` stat widget on Linux following how
> `ram_usage` is done, check it with `cargo clippy --locked --all-targets -- -D warnings` and
> `cargo test --locked`, and keep the change small.

Read the diff before you open the pull request, and say in it that an agent helped and what you
could test (no hardware is fine; say so). Do not let an agent run anything that sends hardware
mode (below).

## Style

Match the code around your change: short doc comments, `anyhow` errors, `log` for diagnostics.
Platform code stays behind `cfg`, and Linux behaviour stays as it is unless the change is about
it. Keep the docs short and plain; update them in the same pull request when behaviour changes.

## Two rules that are easy to miss

- Never send hardware mode to a module, not even in a test: it ignores software mode until it is
  replugged.
- Keep device serial numbers and anything taken from a game (icons, fonts, textures,
  screenshots) out of commits.
