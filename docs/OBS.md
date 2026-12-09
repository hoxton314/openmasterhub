# OBS Studio

`masterhubd` talks to OBS Studio directly over its WebSocket server (obs-websocket 5, built into
OBS 28 and newer). This works on Linux (X11 and Wayland), Windows and macOS. No plugin, no
`obs-cmd` and no global hotkeys are needed, and keys can show what OBS is doing: the live scene
lit, a recording timer, a red key while the mic is muted.

## Set up

1. In OBS: **Tools → WebSocket Server Settings**, tick **Enable WebSocket server**. Note the
   port (default 4455) and, if **Enable Authentication** is on, the password (**Show Connect
   Info** shows it).
2. In OpenMasterHUB: **Settings › OBS**, enter the password (and the URL if OBS runs on another
   port or machine). The status line says **Connected** with OBS's version once it works.

Or in `config.toml`:

```toml
[obs]
url = "ws://127.0.0.1:4455"   # the default; leave out if it matches
password = "your server password"
```

The password is kept in the config in plain text, as OBS keeps it in its own settings.

The service connects while the config uses OBS, retries every few seconds while OBS is closed
and picks up the connection again when OBS starts. Its log says why a connection failed (OBS
not running, wrong password, ...).

## Actions

Pick **OBS** as a control's action in the editor, or write one of these:

| Action | Does |
|---|---|
| `{ obs = { scene = "Live" } }` | switch the program scene |
| `{ obs = { scenes = "next" } }` | the next (`"prev"`: previous) scene in OBS's list, wrapping; good on the dial, a knob or a roller (a fast turn jumps several scenes, switching at most every 150 ms) |
| `{ obs = { record = "toggle" } }` | `toggle`, `start`, `stop` or `pause` (pause or resume) the recording |
| `{ obs = { stream = "toggle" } }` | `toggle`, `start` or `stop` the stream |
| `{ obs = { replay = "save" } }` | `save`, `toggle`, `start` or `stop` the replay buffer |
| `{ obs = { virtualcam = "toggle" } }` | `toggle`, `start` or `stop` the virtual camera |
| `{ obs = { mute = { input = "Mic/Aux" } } }` | mute an audio input; add `state = "on"` or `"off"` to set it instead of toggling |
| `{ obs = { volume = { input = "Mic/Aux", level = "{value}" } } }` | an input's volume: `"+2"`/`"-2"`, `"40"`, or `"{value}"` on a fader. Percent as on OBS's mixer slider |
| `{ obs = { source = { name = "Webcam" } } }` | show or hide a source in the program scene; `scene = "..."` for another scene, `state = "on"`/`"off"` to set |
| `{ obs = { hotkey = "OBSBasic.Screenshot" } }` | trigger any OBS hotkey by its internal name |

Names are OBS's names, case-sensitive. The editor suggests the scenes and audio inputs of the
running OBS.

Pausing needs a recording setup where OBS itself shows a pause button (not available with
Simple output mode's *Same as stream* quality); otherwise OBS ignores it.

## Widgets

A key or the dial can show OBS's state with `widget = { kind = "obs", show = "..." }`. They
update the moment OBS changes and say *OBS offline* while it is not connected.

| `show` | Shows |
|---|---|
| `scene` | the program scene's name |
| `scene`, `name = "Live"` | a tally: lit red while that scene is live. Pair it with the `scene` action on the same key |
| `record` | lit red with the recording time while recording, amber while paused |
| `stream` | lit red with the stream time while live |
| `replay`, `virtualcam` | lit while on |
| `mute`, `name = "Mic/Aux"` | lit red while that input is muted |

```toml
[[profile.page.key]]
index = 0
label = "Live"
press = { obs = { scene = "Live" } }
widget = { kind = "obs", show = "scene", name = "Live" }

[[profile.page.key]]
index = 4
press = { obs = { mute = { input = "Mic/Aux" } } }
widget = { kind = "obs", show = "mute", name = "Mic/Aux" }

[[profile.page.key]]
index = 9
press = { obs = { record = "toggle" } }
widget = { kind = "obs", show = "record" }

[profile.dial]
cw = { obs = { scenes = "next" } }
ccw = { obs = { scenes = "prev" } }
```

A key's `label` replaces the widget's small caption.
