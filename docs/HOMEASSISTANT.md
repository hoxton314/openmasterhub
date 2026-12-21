# Home Assistant

`masterhubd` talks to Home Assistant directly over its websocket API. Keys, the dial, knobs,
rollers and faders can toggle lights and switches, run scenes and scripts, dim a light, ride a
speaker's volume, raise and lower blinds, and call any service. Keys can show an entity's state: a lamp key lit in the
light's own colour, a temperature, a door that is open. This works on Linux, Windows and macOS,
with no add-on or integration to install in Home Assistant.

## Set up

1. In Home Assistant: open your **profile** (bottom left) → **Security** → **Long-lived access
   tokens** → **Create token**. Copy the token; Home Assistant shows it only once.
2. In OpenMasterHUB: **Settings › Home Assistant**, paste the token, and enter the address if
   it is not `http://homeassistant.local:8123`. The status line says **Connected** with Home
   Assistant's version and the number of entities once it works.

Or in `config.toml`:

```toml
[homeassistant]
url = "http://192.168.1.20:8123"   # default http://homeassistant.local:8123
token = "eyJhbGciOi..."
```

`url` is the address you open Home Assistant at in a browser; `http://` becomes `ws://` and
`/api/websocket` is added. A full websocket URL (`ws://host:8123/api/websocket`) works too.

The token is kept in the config in plain text and can do anything your Home Assistant user can.
Consider a separate, non-administrator Home Assistant user for the hub. It is left out of what
the config shares: **Settings › Config file › Export all** (Restore keeps the token already set)
and the MCP server's `get_config`. Backups keep it, and on Linux and macOS they are readable
by your user only.

Only plain `http://` (`ws://`) is supported for now. If Home Assistant is only reachable over
`https://` (Nabu Casa, a reverse proxy with TLS), use its local `http://` address on your
network instead.

The service connects while the config uses Home Assistant, retries with a growing pause (up to
30 s) while it is unreachable, and reconnects after Home Assistant restarts. Its log says why a
connection failed (nothing answering, a refused token, ...).

## Actions

Pick **Home Assistant** as a control's action in the editor, or write one of these:

| Action | Does |
|---|---|
| `{ homeassistant = { toggle = "light.desk" } }` | toggle an entity (`homeassistant.toggle`): lights, switches, fans, covers, input booleans, ... |
| `{ homeassistant = { turn_on = "scene.movie_night" } }` | turn an entity on; activates a scene, runs a script |
| `{ homeassistant = { turn_off = "light.desk" } }` | turn an entity off |
| `{ homeassistant = { brightness = { entity = "light.desk", level = "+10" } } }` | a light's brightness: `"+10"`/`"-10"` step by points, `"40"` sets it, `"{value}"` follows a fader. 0 % turns the light off |
| `{ homeassistant = { volume = { entity = "media_player.kitchen", level = "{value}" } } }` | a media player's volume, with `level` as for `brightness` |
| `{ homeassistant = { position = { entity = "cover.office_blind", level = "+5" } } }` | a cover's position (blinds, shades, garage doors): 100 % open, 0 % closed; `level` as for `brightness` |
| `{ homeassistant = { stop = "cover.office_blind" } }` | stop a moving cover where it is |
| `{ homeassistant = { call = { service = "media_player.media_next_track", entity = "media_player.tv" } } }` | any service; `entity` is optional, and `data = { ... }` goes into the call as it is |

Entity ids are Home Assistant's (`light.desk`, not the friendly name). The editor searches the
entities of the connected Home Assistant by id and by name.

Service calls are not waited for, so a long script never holds up the dial; a call that fails
is written to the service log with Home Assistant's reason. A fast fader drag sends only its
latest position.

Covers move slowly and report where they are, not where they are going, so a fast turn keeps
stepping from the position last asked for while the cover moves (and for 3 s after a step). Once
it stops, the next step starts from the position it reports. A cover that reports no position
opens or closes all the way on a step instead. Blinds on a knob, open on a clockwise turn, stop on
a press:

```toml
[[profile.knob]]
index = 0
cw = { homeassistant = { position = { entity = "cover.office_blind", level = "+5" } } }
ccw = { homeassistant = { position = { entity = "cover.office_blind", level = "-5" } } }
press = { homeassistant = { stop = "cover.office_blind" } }

[[profile.fader]]
index = 0
change = { homeassistant = { position = { entity = "cover.office_blind", level = "{value}" } } }
```

A `call` with data, e.g. a red light with a two second fade:

```toml
press = { homeassistant = { call = { service = "light.turn_on", entity = "light.desk", data = { rgb_color = [255, 0, 0], transition = 2 } } } }
```

## Widgets

A key or the dial can show an entity with `widget = { kind = "homeassistant", entity = "..." }`.
It updates the moment Home Assistant reports a change, and says *HA offline* while not connected.

| The entity is | The key shows |
|---|---|
| on, open, playing, home, unlocked, ... | the state, lit: a light in its own colour with its brightness (`75%`), a cover with how far it is open (`60%`, live while it moves), everything else amber |
| off, closed, idle, ... | the state, dimmed |
| a number (a sensor) | its value with its unit, e.g. `21.5°C` |
| an alarm that is triggered | *Alarm*, lit red |
| unavailable or unknown | `N/A` |

The small caption is the entity's friendly name; a key's `label` replaces it.

```toml
[[profile.page.key]]
index = 0
press = { homeassistant = { toggle = "light.desk" } }
widget = { kind = "homeassistant", entity = "light.desk" }

[[profile.page.key]]
index = 1
widget = { kind = "homeassistant", entity = "sensor.office_temperature" }

[profile.dial]
cw = { homeassistant = { brightness = { entity = "light.desk", level = "+5" } } }
ccw = { homeassistant = { brightness = { entity = "light.desk", level = "-5" } } }
press = { homeassistant = { toggle = "light.desk" } }
```

## Second looks and LEDs

A key's or the dial's second look, and an LED rule, can follow an entity:

```toml
when = { homeassistant = { entity = "light.desk" } }                               # while it is on
when = { homeassistant = { entity = "alarm_control_panel.home", state = "armed_away" } }  # while in that state
```

Without `state` it holds while a widget for the entity would light up; with `state` while the
state is exactly that (case-insensitive).

## For other programs

`get_homeassistant` on the service's socket answers with the connection, Home Assistant's
version and every entity (`id`, `name`, `state`); services that support it list the capability
`homeassistant`. `run_action` runs a `homeassistant` action like any other.
