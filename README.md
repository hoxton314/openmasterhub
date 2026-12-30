<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" width="96" alt="OpenMasterHUB icon">
</p>

<h1 align="center">OpenMasterHUB</h1>

<p align="center">
  <b>Your MasterHUB, without the vendor app.</b><br>
  Open-source driver, service and desktop app for the Cooler Master MasterHUB modular controller,
  on Linux, Windows and macOS.
</p>

<p align="center">
  <a href="https://github.com/hoxton314/openmasterhub/releases/latest"><img src="https://img.shields.io/github/v/release/hoxton314/openmasterhub?label=release&color=7aa2f7" alt="Latest release"></a>
  <a href="https://aur.archlinux.org/packages/openmasterhub-bin"><img src="https://img.shields.io/aur/version/openmasterhub-bin?label=AUR&color=bb9af7" alt="AUR"></a>
  <a href="https://github.com/hoxton314/openmasterhub/actions/workflows/ci.yml"><img src="https://github.com/hoxton314/openmasterhub/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-9ece6a" alt="License: MIT"></a>
</p>

<p align="center">
  <img src="docs/screenshots/01-editor.png" alt="OpenMasterHUB editor: a live picture of the hub with launcher keys, system gauges, a volume dial and three knobs, the profiles of the active setup on the left">
</p>

## Why OpenMasterHUB

- **Every shipping module works:** Base, 15-key IPS keypad, 5 faders, 3 knobs, 2 rollers and the
  dial with its 240×240 screen, all verified on hardware on Linux and Windows. On macOS the
  roller sends no input yet (see [macOS](#macos)).
- **What you see is your hub.** The editor draws your modules where they sit on your desk, turned
  the way you placed them, with what every screen shows right now, flat or as a 3D model you can
  turn. Click anything to change it.
- **Setups for every mood.** Let the hub follow the app in front, step through scenes by hand
  while you stream, or mix both and pin a profile for a while.
- **Live keys.** Clock, CPU/GPU load and temperature, RAM, volume and now playing with cover art,
  drawn right on the keys and the dial (now playing is not available on macOS).
- **Make it yours.** Three built-in themes and your own as a small JSON file.
- **Plain text config, small and native.** One TOML file for your dotfiles, a Rust background
  service and a Tauri app. No Electron, no account, no cloud.

## A tour

### Click a control, edit it

<img src="docs/screenshots/03-key.png" alt="Key editor: design, image or live widget, refresh rate and the press and release actions" width="100%">

The default playback keys use ⏮ (previous), ⏯ (play/pause) and ⏭ (next). Use any of these
symbols as the entire label on a key without an image to draw it in the key’s text colour,
even if your font lacks the symbol.

Click a key to set its label, colours, icon (PNG, JPEG or animated GIF) or live widget, and what
it does on press, release and hold:

- **Keys** sends shortcuts and media keys (`ctrl+shift+t`, `playpause`, `f13`).
- **Volume** and **Mute** change the default output, another output, a microphone, one app
  (Discord, Spotify) or a group of apps (all your games), on Linux and Windows alike. macOS changes
  output and input devices only; it has no per-app volume.
- **Media** plays, pauses and skips tracks. On Linux it talks to the player directly over MPRIS,
  so it needs no `playerctl` or compositor binding, and can target one player (`spotify`).
  Windows and macOS send the media key.
- **Command** runs anything: scripts, `playerctl`, `hyprctl`, `cmd` on Windows.
- **Page**, **Folder**, **Back**, **Profile**, **Setup** and **Pin** move around your own layouts,
  so 15 keys hold as many actions as you need.

To show something larger, such as what is playing or a picture, give a key a **Size** of more than
one key: it is drawn across all their screens, and pressing any of them runs its action.

A key or the dial can have a **second look** while something holds: a mic key turns red with
*Muted* while the microphone (or an app, or an audio group) is muted, a key lights up while OBS
records or a Home Assistant light is on, or while any shell command succeeds (`pgrep -x obs`).
The Base light, knob rings and fader tracks can change colour or effect the same way, set under
each light in the editor.

Every edit reaches the hardware at once and can be undone (`Ctrl Z`). Badges on the canvas show
which keys are pinned on every profile, drawn by another program, or inherited from a base
profile, and **Why Desktop?** explains in one line why the hub shows what it shows.

### Flat or in 3D

<img src="docs/screenshots/08-3d.png" alt="The editor's 3D view: the Base with the keypad, rollers, dial and knobs as a 3D model, a knob selected, its turn and press actions, ring colour and ring brightness on the right" width="100%">

The **2D / 3D** switch on the canvas turns the flat picture into a model of your hub, built from
scans of the real hardware. It shows the same live key and dial pictures, LED colours and fader
positions, and you click controls in it the same way. Drag to look around, or jump to the
*Angled*, *Top* and *Front* views. The 3D view loads the first time you open it and gives its
memory back when you leave it; without WebGL the app stays in 2D.

### Dial, knobs, rollers and faders

<img src="docs/screenshots/04-dial.png" alt="Dial editor with a volume gauge on its round screen and turn left, turn right, press and release actions" width="100%">

The dial has its own round screen with any widget or image, actions for turning, pressing and a
long press. Each knob has a turn and a press action and its own ring colour, rollers scroll or
zoom, and faders set the volume or send their position (`{value}`) to a command. Five faders make
a mixer: master, Discord, Spotify, a "Games" group and the microphone.

Every module's lights have their own brightness, down to a single knob ring or fader strip, and
can be switched off. A profile can override the colours and the brightness, and the keypad and
dial screens each have their own backlight level.

### Setups: follow the app, switch by hand, or both

<img src="docs/screenshots/05-setups.png" alt="Setups page with Work (follows the focused app), Stream (manual, four scenes) and Play, plus templates for a new setup" width="100%">

A setup is a set of profiles plus how they switch:

- **Follow** changes the profile with the app in front. Give each profile window classes (or
  `.exe` names on Windows) with `*` wildcards, pick them from the windows open right now, and
  try a window to see which profile it would get. Works on Hyprland, Sway (the Wayland app id,
  or the class for XWayland windows) and KDE Plasma (the KWin script loads by itself), on
  Windows and on macOS (the frontmost app's bundle id, such as `com.obsproject.obs-studio`).
- **Manual** keeps the profiles in order and ignores focus: step through *Starting soon → Live →
  BRB → Ending* from the dial, a key or a shortcut.
- **Hybrid** follows the app until you **pin** a profile, and the pin lets go on a timeout, the
  next app or the same shortcut.

Profiles can inherit from a base profile, so a "Blender" profile only lists the keys it changes.
Switch setups from the tray, a global shortcut (X11 and Windows; on Wayland bind
`masterhubd ctl setup Stream` in your compositor), the command palette or a long press on the
dial. The Base LED blinks in the setup's colour and, if you opt in, a small toast says what
changed:

<p align="center">
  <img src="docs/screenshots/10-toast.png" width="320" alt="Switch toast: Setup switched by Ctrl Alt F12 to Stream, with Undo">
</p>

### Library: start from a template

<img src="docs/screenshots/06-library.png" alt="Library with integrations (game modes, Claude Code, live surface) and profile templates for Blender, Streaming, Godot and a volume mixer" width="100%">

Templates for whole profiles (Blender, OBS streaming, Godot, a volume mixer), single controls
and setups, filtered by module, category, author and what you have installed. Import a `.toml`
someone shared, or turn on an integration.

The Library is open: templates merged into [`library/`](library/README.md) show up in the app
within about an hour, credited to their author, and you can add yours with a pull request.

### Global keys, LEDs and the hub itself

<img src="docs/screenshots/09-global.png" alt="Global page: a key pinned on every profile, Base and knob ring colours, Claude Code flash, backlight and orientation" width="100%">

Pin a key to every profile (except the setups you exclude), set the Base and knob ring colours,
backlight and orientation, and choose what the Base light reports.

### Command palette

<img src="docs/screenshots/07-palette.png" alt="Command palette listing profiles with their window rules, then controls" width="100%">

`Ctrl K` finds any profile, control, action or setting and jumps there, or switches the hub.

### Themes you can share

<img src="docs/screenshots/02-themes.png" alt="The editor in the Dark, Light and Signal themes" width="100%">

Dark, Light and Signal ship with the app. A theme is one JSON file of colours, type, radii and
motion that can inherit from a built-in one; drop yours in `~/.config/openmasterhub/themes/` and
it shows up in Settings. Format and schema: [`docs/THEMES.md`](docs/THEMES.md).

### Claude Code on the Base LED and keys

The Base light flashes when one of your Claude Code sessions needs an answer, turns green when
a session is ready for a new prompt and blue while they work. The Claude profile gives every
open session (in the Claude app or a terminal) its own key, with its name and a mascot on a
background in the colour of its status; press it to jump to that session. Sessions can be
sorted with the ones waiting for you first, and the left roller pages through more sessions
than keys. Setup: [`docs/CLAUDE_CODE.md`](docs/CLAUDE_CODE.md).

### OBS Studio

Switch scenes, start and stop recording or streaming, save replays, mute inputs, ride their
volume on a fader and show or hide sources, straight over OBS's own WebSocket server: no plugin
and no hotkeys, so it works on Wayland too. Keys light up with the live scene, a recording
timer or a muted mic. Setup and every action: [`docs/OBS.md`](docs/OBS.md).

### Home Assistant

Toggle lights and switches, run scenes and scripts, dim a light on the dial, raise and lower
blinds on a knob or ride a speaker's volume on a fader, or call any service, over Home Assistant's own websocket API with a
long-lived access token. Keys show an entity live: a lamp lit in its own colour, a temperature,
an open door. Setup and every action: [`docs/HOMEASSISTANT.md`](docs/HOMEASSISTANT.md).

### Live surface for other programs

Other programs can take over keys, the dial, knobs, rollers, faders and LEDs through the
service's local socket: they draw their own key and dial images, get the inputs, dim the
screens and run config actions, while the config keeps working under them. Claims can follow
the focused app, and the editor shows who draws what. Protocol:
[`docs/LIVE_SURFACE.md`](docs/LIVE_SURFACE.md).

### AI agents over MCP (opt-in)

Let Claude or another AI agent set up your hub for you: "make an OBS profile with scene keys
and a mic mute on the dial" or "add a hybrid Stream setup". Turn on **Settings › AI agents ›
Run MCP server** and connect the agent with the command shown there (`claude mcp add --scope
user openmasterhub -- masterhubd mcp`). The agent reads the modules, the live state and every
profile, edits profiles, pages, keys, dial, knob, fader and roller actions and setups, and
switches or pins profiles. Every change is checked like the app's before it is saved. Tools and
safety: [`docs/MCP.md`](docs/MCP.md).

<img src="docs/screenshots/11-agents.png" alt="Settings, AI agents: the Run MCP server switch turned on, the command for Claude Code and the JSON for Claude Desktop and other MCP clients" width="100%">

### Game modes (opt-in)

Cyberpunk 2077, Deadlock, WoW Forever and Crimson Desert get their own keys, dial readouts
and intro while they have focus (from Dawid Gorczyca's PULPIT). Every game is off until you
switch it on in the Library, which shows what it will install and extract before you approve.
Nothing from any game ships with OpenMasterHUB: the look is read from your own install. See
[`docs/GAME_MODES.md`](docs/GAME_MODES.md).

### Starts with your session

<img src="docs/screenshots/12-service.png" alt="Settings, Service: the service status with a restart button, three Start with my session switches for the service, the app in the tray and game modes, and the service log" width="100%">

**Settings › Service** chooses what starts when you log in: the service, the app hidden in the
tray and the game-mode service. It also shows whether the service runs, restarts it and keeps
its log one click away.

### First run

The app greets you with a short walk-through: it checks the service, USB access and focus
tracking, draws the modules it found where they sit, and helps you pick your first setup.

## Install

| Platform | Package |
| --- | --- |
| **Arch Linux** | `yay -S openmasterhub-bin` ([AUR](https://aur.archlinux.org/packages/openmasterhub-bin)) |
| **Windows** | `OpenMasterHUB_<version>_x64-setup.exe` from the [latest release](https://github.com/hoxton314/openmasterhub/releases/latest) |
| **macOS** (Apple silicon) | `OpenMasterHUB_<version>_aarch64.dmg` from the [latest release](https://github.com/hoxton314/openmasterhub/releases/latest); see [macOS](#macos) |
| **Anything else** | build from source, below |

Quit the vendor MasterHUB app first, because the two fight over the modules.

### Arch Linux (AUR)

```sh
paru -S openmasterhub-bin        # or yay -S openmasterhub-bin
systemctl --user enable --now masterhubd
```

The package installs the udev rule (access for the logged-in user), the systemd user unit and
the app launcher entry.

### Windows

Run the installer. It installs for your user only (no admin rights), starts the service at login
and adds OpenMasterHUB to the Start menu. The installer is not code-signed yet, so SmartScreen
asks once (*More info → Run anyway*). On first run the service writes a starter config to
`%APPDATA%\openmasterhub\config.toml`, and the log goes to
`%LOCALAPPDATA%\openmasterhub\masterhubd.log`.

Volume uses Core Audio and now playing uses the Windows media sessions (Spotify, browsers and
most players). Windows has no temperature sensors a normal user can read, so `cpu_temp` (and
the GPU widgets without an NVIDIA driver) show values while
[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) runs.
If WMI has no reading, the service tries `http://127.0.0.1:8085/data.json`. In
LibreHardwareMonitor, enable **Options → Remote Web Server** and use the loopback address
`127.0.0.1` on port `8085`. Open the URL locally to check that it returns sensor data.
Only the local endpoint without authentication is supported. Keep the server restricted
to loopback. Older WMI setups need no changes.

### macOS

Open the DMG and drag OpenMasterHUB to Applications. The app is not notarised yet, so the first
time macOS refuses it: choose **Open Anyway** in System Settings › Privacy & Security, or run
`xattr -dr com.apple.quarantine /Applications/OpenMasterHUB.app`. The app starts the bundled
service and asks for **Accessibility**, which key and media-key actions need. Switch
OpenMasterHUB on in that list and reopen the app. **After every update, remove the old
OpenMasterHUB entry from the list and switch the new one on**: unsigned builds are a new app to
macOS each time, and the old entry silently stops applying.

Config: `~/Library/Application Support/openmasterhub/config.toml`; log:
`~/Library/Logs/openmasterhub/masterhubd.log`. The roller does not send input on macOS yet, and
per-app volume and now playing are not available. Details, permissions and limits:
[`docs/MACOS.md`](docs/MACOS.md).

### From source (Linux)

```sh
# Access to the modules for the logged-in user
sudo install -m644 udev/70-masterhub.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger

# Build and install the binaries to ~/.cargo/bin
cargo install --path crates/masterhubd
(cd app && npm ci && npx tauri build --no-bundle) && install -m755 target/release/openmasterhub ~/.cargo/bin/

# Run the service at login (the unit expects /usr/bin; point it at ~/.cargo/bin)
mkdir -p ~/.config/systemd/user
sed "s|/usr/bin/|$HOME/.cargo/bin/|" dist/masterhubd.service > ~/.config/systemd/user/masterhubd.service
systemctl --user enable --now masterhubd

# App launcher entry
install -Dm644 dist/org.openmasterhub.OpenMasterHub.desktop ~/.local/share/applications/org.openmasterhub.OpenMasterHub.desktop
```

Virtual key presses use `/dev/uinput`, which the logged-in user can normally access. Volume
actions and widgets talk to PipeWire (`pipewire-pulse`) or PulseAudio directly, and GPU widgets
use NVML (NVIDIA) or sysfs (AMD).

**Tray and shortcuts.** The app lives in the tray (on Linux this needs `libayatana-appindicator`;
without it the window just quits on close). In the tray it keeps no window, so it uses no video
memory: a closed window is unloaded after 5 seconds and opens again where you left it. On Linux an
open window that has not been on screen for 30 seconds drops the 3D view until you focus it again. Settings › Service chooses what starts at login: the
service, the app in the tray (`openmasterhub --hidden`, through the Run key on Windows, a LaunchAgent on
macOS or an XDG autostart entry on Linux) and the game-mode service. Global shortcuts work on X11 and Windows; on Wayland
bind `masterhubd ctl setup NAME|next|prev`, `masterhubd ctl profile NAME|next|prev` and
`masterhubd ctl pin` in your compositor. The switch toast is off by default
(`[app.feedback] toast = true`, or Settings › Feedback); on Wayland it needs `gtk-layer-shell` and
a compositor with `wlr-layer-shell` (Hyprland, Sway, KDE; not GNOME).

### Sleep after inactivity (optional)

Under **Backlight and orientation**, set **Sleep after** to blank the keypad,
dial and LEDs after a period without hub input. The default is **Never**.
For a custom interval, set `idle_minutes = 60` for one hour at the top of
`config.toml`, before the first table. Zero disables the timer. Changes
take effect without a restart.

Widget updates and desktop activity leave the timer alone. Press a hub
button or move a control to wake. The wake gesture and its release are
consumed. Pause briefly before using the control again. If you also follow
Hyprland monitor power, waking the monitors restarts the idle timer.

### Follow monitor power on Hyprland (optional)

Turn on **Sleep with monitors** under **Backlight and orientation**, or
set `hyprland_dpms = true` at the top of `config.toml`, before the first
table. The setting defaults to off and takes effect without a restart.

The service checks Hyprland every 400 ms. When all enabled monitors enter
DPMS off, the hub turns off the keypad and dial backlights and module LEDs.
The desktop's idle policy determines the timeout. A lock screen or screensaver
on a powered monitor leaves the hub on.

Waking any monitor restores the current page, brightness, lights and live
claims. Keyboard and mouse wake follow your Hyprland settings. Press a hub
button or move a dial, knob, roller or fader to request monitor wake.
The wake gesture and its release are consumed. Wait for the displays to
return before using the control again. Waking does not unlock the desktop.

## Developing the app

```sh
cd app
npm ci
npx tauri dev        # the app, talking to a running masterhubd
npm run dev          # just the UI in a browser at http://localhost:5174, with a sample hub
```

## Configure

Open **OpenMasterHUB**, click a key, knob, fader, roller or the dial, and edit it. Changes
apply to the hardware immediately. The configuration lives in
`~/.config/openmasterhub/config.toml` (Windows: `%APPDATA%\openmasterhub\config.toml`, macOS:
`~/Library/Application Support/openmasterhub/config.toml`); see [`examples/config.toml`](examples/config.toml) for
every option. The service reloads the file when it is edited by hand.

## Components

| Crate | What it is |
|---|---|
| `masterhub-proto` | Wire protocol: command encoding and input decoding, no I/O |
| `masterhub-core` | Config model, Base slot layout, face/widget rendering, IPC protocol and client |
| `masterhubd` | Background service: drives the hardware over hidraw, profiles/pages/folders, live widgets, per-app profiles (Hyprland, Sway or KDE Plasma on Linux, focused program on Windows, frontmost app's bundle id on macOS), local IPC for the app |
| `masterhub-games` | Opt-in game modes over the live surface ([`docs/GAME_MODES.md`](docs/GAME_MODES.md)); `masterhub-games-render` draws their faces |
| `app/` (`openmasterhub`) | Tauri desktop app (Svelte UI): live picture of your hub, click-to-configure editor, setups, library, themes |

Protocol documentation: [`docs/PROTOCOL.md`](docs/PROTOCOL.md) (verified on hardware) and
`docs/protocol-*.md` (reverse-engineering notes on the vendor's SDK). Open hardware questions
(the "DisplayPort" USB-C port, chaining Bases, custom modules): [`docs/HARDWARE.md`](docs/HARDWARE.md).

## Notes

- On Linux, if the keypad or dial stays blank after a warm reboot and the service logs
  repeated software-mode SET timeouts (error 110), set `Environment=MASTERHUB_USB_RECOVERY=1`
  in a `[Service]` drop-in for `masterhubd`. During the first 90 seconds, two consecutive
  timeouts trigger one USB reset attempt per affected display. A successful SET ends recovery
  for that display. The service needs write access to the individual USB device node.
- After the vendor app (or anything else) switches the keypad/dial to hardware mode, they
  ignore software mode until the MasterHUB is unplugged and replugged. `masterhubd` never sends
  hardware mode and tells you in its log when a replug is needed.
- The dial needs firmware 01.00.04.00 or newer; on 01.00.03.00 it shows a garbled band instead of
  images. The app and the log tell you when an update is needed: stop `masterhubd`, update the
  firmware with Cooler Master's MasterHUB app, quit it, then replug the MasterHUB.
- `tools/` contains the Python probe and usbmon scripts used while reverse-engineering, and
  `typec-probe.sh` for the USB-C tests in `docs/HARDWARE.md`.
- `docs/protocol-*.md` and `docs/app-architecture.md` describe the *vendor's* SDK and app, as
  decompiled, not this repository's code. [`docs/PROTOCOL.md`](docs/PROTOCOL.md) is what was
  verified on hardware.
- Contributing, including a first pull request: [`CONTRIBUTING.md`](CONTRIBUTING.md).
- Releases and the AUR package are built by CI; see [`docs/RELEASING.md`](docs/RELEASING.md).
- What comes next: [`docs/ROADMAP.md`](docs/ROADMAP.md).
