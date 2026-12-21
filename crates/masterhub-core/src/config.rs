//! TOML configuration, shared by the service (reads it) and the GUI (edits it).
//! See `examples/config.toml`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use masterhub_proto::{ModuleKind, Rgb};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Settings of the desktop app (theme, density, …). The service ignores them.
    #[serde(default, skip_serializing_if = "AppSettings::is_empty")]
    pub app: AppSettings,
    /// TTF/OTF font for labels. Defaults to `fc-match sans:bold`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<PathBuf>,
    /// LCD backlight, 0..=100: one level for keypad and dial, or `{ keypad, dial }`.
    #[serde(default)]
    pub backlight: Backlight,
    /// Blank displays and LEDs after this many minutes without hub input (unset or zero disables).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u16>,
    /// Follow Hyprland monitor power and let hub input wake the monitors.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hyprland_dpms: bool,
    /// How long a key or the dial is held before its `long_press` action runs, in ms
    /// ([`LONG_PRESS_MS`] when unset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Leds::is_empty")]
    pub leds: Leds,
    /// Base LED colours for tool status, such as Claude Code sessions (`masterhubd claude-hook`).
    #[serde(default, skip_serializing_if = "StatusLeds::is_default")]
    pub status: StatusLeds,
    /// How the Base is placed on the desk. `auto` follows its tilt sensor. With several Bases
    /// this is the default; `[[base]]` sets one Base's own.
    #[serde(default, skip_serializing_if = "Orientation::is_auto")]
    pub orientation: Orientation,
    /// Settings of one Base, by serial (see [`BaseConfig`]).
    #[serde(default, rename = "base", skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<BaseConfig>,
    /// Turn key and dial images so they read upright from the user's side, whatever way the
    /// Base and the modules are rotated.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub upright: bool,
    /// Keys shown at the same place on every keypad page and folder of every profile, over
    /// the page's own key there, e.g. a key that opens the Claude profile from anywhere.
    #[serde(default, rename = "pinned", skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<PinnedKey>,
    /// Sets of profiles the user switches between (see [`Setup`]). None: one implicit setup,
    /// see [`Config::effective_setups`].
    #[serde(default, rename = "setup", skip_serializing_if = "Vec::is_empty")]
    pub setups: Vec<Setup>,
    /// The first profile is the default; it is used when no other profile matches the
    /// focused application.
    #[serde(default, rename = "profile", skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<Profile>,
    /// Named sets of apps that one `volume` or `mute` action controls together.
    #[serde(default, rename = "audio_group", skip_serializing_if = "Vec::is_empty")]
    pub audio_groups: Vec<AudioGroup>,
    /// OBS Studio's websocket server, for `obs` actions and widgets.
    #[serde(default, skip_serializing_if = "ObsSettings::is_empty")]
    pub obs: ObsSettings,
    /// Home Assistant's websocket API, for `homeassistant` actions, widgets and conditions.
    #[serde(default, skip_serializing_if = "HaSettings::is_empty")]
    pub homeassistant: HaSettings,
    /// hox-commander's hub, for `hoxc` actions and widgets (see [`HoxcSettings`]).
    #[serde(default, skip_serializing_if = "HoxcSettings::is_empty")]
    pub hoxc: HoxcSettings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            app: AppSettings::default(),
            font: None,
            backlight: Backlight::default(),
            idle_minutes: None,
            hyprland_dpms: false,
            long_press_ms: None,
            leds: Leds::default(),
            status: StatusLeds::default(),
            orientation: Orientation::Auto,
            bases: Vec::new(),
            upright: true,
            pinned: Vec::new(),
            setups: Vec::new(),
            profiles: Vec::new(),
            audio_groups: Vec::new(),
            obs: ObsSettings::default(),
            homeassistant: HaSettings::default(),
            hoxc: HoxcSettings::default(),
        }
    }
}

fn default_backlight() -> u8 {
    80
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// `[app]`: settings of the desktop app, kept in the same file so they travel with it. The
/// service parses and ignores them; keys it does not know are kept as they are.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    /// A theme id (bundled or user), or `"system"`: follow the OS between `theme_dark` and
    /// `theme_light`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_dark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_light: Option<String>,
    /// `compact` or `comfortable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<String>,
    /// `system`, `on` or `off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduce_motion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_run_done: Option<bool>,
    /// How setup and profile switches are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Feedback>,
    /// Which switches get the toast: `switches` (default; the ones the user made), `all`
    /// (also follow-mode changes caused by the focused window) or `off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<String>,
    /// `masterhubd mcp` (the MCP server for AI agents) runs only when this is `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<bool>,
    /// Settings of newer app versions, kept unchanged.
    #[serde(flatten)]
    pub other: toml::Table,
}

impl AppSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `[app.feedback]`: what the app shows on a switch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    /// A toast near the tray (off unless `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toast: Option<bool>,
    /// A card on the dial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<bool>,
    /// The Base LED blinks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub led: Option<bool>,
    /// Also while a fullscreen window is focused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_fullscreen: Option<bool>,
    #[serde(flatten)]
    pub other: toml::Table,
}

/// The name of the setup a config without `[[setup]]` has.
pub const IMPLICIT_SETUP: &str = "Default";

/// `[[setup]]`: a set of profiles the user switches between, e.g. Work, Stream, Play. A profile
/// listed in several setups is the same profile (linked).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub name: String,
    /// Default: follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SetupMode>,
    /// Profiles in priority (follow, hybrid) or cycle (manual) order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<String>,
    /// Follow and hybrid: the profile used when no rule matches; never one of `profiles`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// LED blink, dial card ring and UI colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Global shortcut that switches to this setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// Show a dial card on profile changes in this setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_on_dial: Option<bool>,
    /// Manual: after the last profile comes the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// Manual: global shortcut for the next profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Manual: global shortcut for the previous profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev: Option<String>,
    /// Hybrid: global shortcut that pins the live profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Hybrid: when a pin ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<ReleasePolicy>,
    /// Hybrid, `release = "timeout"`: minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_after: Option<u32>,
}

impl Setup {
    pub fn mode(&self) -> SetupMode {
        self.mode.unwrap_or_default()
    }

    /// Global shortcuts this setup defines (empty strings left out).
    pub fn shortcuts(&self) -> impl Iterator<Item = &str> {
        [&self.shortcut, &self.next, &self.prev, &self.pin].into_iter().flatten().map(String::as_str).filter(|s| !s.trim().is_empty())
    }
}

/// How a setup picks its live profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupMode {
    /// The first profile whose apps match the focused window, else the fallback.
    #[default]
    Follow,
    /// The user steps through the profiles.
    Manual,
    /// Follow, until the user pins a profile.
    Hybrid,
}

/// When a hybrid setup's pin ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleasePolicy {
    /// The pin shortcut or action again.
    #[default]
    SameTrigger,
    /// After `release_after` minutes.
    Timeout,
    /// When another app is focused.
    NextApp,
}

/// `[[base]]`: settings of one Base, by serial, over the global ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseConfig {
    pub serial: String,
    /// This Base's orientation; the global `orientation` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
}

impl Config {
    /// Orientation of the Base `serial`: its own `[[base]]` one, else the global one.
    pub fn orientation_of(&self, serial: &str) -> Orientation {
        self.bases.iter().find(|b| b.serial == serial).and_then(|b| b.orientation).unwrap_or(self.orientation)
    }
}

/// How the Base lies on the desk, as seen by the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Follow the Base's tilt sensor when it reports; landscape until then. The sensor reports
    /// only while the Base sits at a stand's angle, so flat on a desk this stays as it was.
    #[default]
    Auto,
    Portrait,
    Landscape,
    PortraitFlipped,
    LandscapeFlipped,
}

impl Orientation {
    pub const ALL: [Orientation; 5] =
        [Self::Auto, Self::Portrait, Self::Landscape, Self::PortraitFlipped, Self::LandscapeFlipped];

    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
            Self::PortraitFlipped => "Portrait, upside down",
            Self::LandscapeFlipped => "Landscape, upside down",
        }
    }

    /// Clockwise rotation (0/90/180/270) from the Base's vertical frame to the user's view.
    /// `sensor` is the Base's "horizontal" report, if it sent one.
    pub fn rotation(self, sensor: Option<bool>) -> u16 {
        match self {
            Self::Portrait => 0,
            Self::Landscape => 90,
            Self::PortraitFlipped => 180,
            Self::LandscapeFlipped => 270,
            Self::Auto => match sensor {
                Some(false) => 0,
                _ => 90,
            },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    /// Window classes that activate this profile (case-insensitive, `*` wildcards),
    /// e.g. `["obs", "steam_app_*"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// Controls this profile does not set come from this profile (by page position, folder
    /// name, index or side).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Avatar colour in the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Description shown in the app (templates, cards).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Listed under Games in the app (`None`: when one of `apps` is a Steam game,
    /// `steam_app_*`). Only for the app; the service treats every profile alike.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<bool>,
    /// Overrides the global LED colours while this profile is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leds: Option<Leds>,
    /// Keypad pages, cycled with `page = "next"` / `"prev"`.
    #[serde(default, rename = "page", skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<Page>,
    /// Keypad folders, opened with `folder = "<name>"` and left with `back`.
    #[serde(default, rename = "folder", skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<DialConfig>,
    #[serde(default, rename = "fader", skip_serializing_if = "Vec::is_empty")]
    pub faders: Vec<FaderConfig>,
    #[serde(default, rename = "knob", skip_serializing_if = "Vec::is_empty")]
    pub knobs: Vec<KnobConfig>,
    #[serde(default, rename = "roller", skip_serializing_if = "Vec::is_empty")]
    pub rollers: Vec<RollerConfig>,
    /// Modules with controls of their own in this profile (a second keypad with its own pages).
    #[serde(default, rename = "module", skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleConfig>,
}

/// One module's own controls in a profile, by serial: a second keypad with its own pages, a
/// second dial with its own actions. A module without one shows the profile's controls, so
/// every keypad shows the same pages unless one is given its own. Its controls do not fall
/// through to the profile or to pinned keys; a base profile's section for the same module is
/// used when the profile has none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleConfig {
    pub serial: String,
    /// Name shown in the app ("Left keypad").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, rename = "page", skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<Page>,
    #[serde(default, rename = "folder", skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<DialConfig>,
    #[serde(default, rename = "fader", skip_serializing_if = "Vec::is_empty")]
    pub faders: Vec<FaderConfig>,
    #[serde(default, rename = "knob", skip_serializing_if = "Vec::is_empty")]
    pub knobs: Vec<KnobConfig>,
    #[serde(default, rename = "roller", skip_serializing_if = "Vec::is_empty")]
    pub rollers: Vec<RollerConfig>,
    /// LED overrides for this module only, applied per field over the profile's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leds: Option<Leds>,
}

impl ModuleConfig {
    /// Whether it gives a module of `kind` controls of its own.
    pub fn sets(&self, kind: ModuleKind) -> bool {
        match kind {
            ModuleKind::Keypad => !self.pages.is_empty() || !self.folders.is_empty(),
            ModuleKind::Dial => self.dial.is_some(),
            ModuleKind::Knob => !self.knobs.is_empty(),
            ModuleKind::Fader => !self.faders.is_empty(),
            ModuleKind::Roller => !self.rollers.is_empty(),
            ModuleKind::Base => false,
        }
    }

    /// Page `view`: the page at that position, or the folder of that name.
    pub fn page_for(&self, view: PageView) -> Option<&Page> {
        match view {
            PageView::Folder(name) => self.folders.iter().find(|f| f.name == name),
            PageView::Page(n) => self.pages.get(n),
        }
    }

    fn controls(&self) -> Controls<'_> {
        Controls { pages: &self.pages, folders: &self.folders, dial: self.dial.as_ref(), faders: &self.faders, knobs: &self.knobs, rollers: &self.rollers }
    }
}

/// The controls of a profile, or of one of its module sections, for walking them alike.
#[derive(Debug, Clone, Copy)]
pub struct Controls<'a> {
    pub pages: &'a [Page],
    pub folders: &'a [Page],
    pub dial: Option<&'a DialConfig>,
    pub faders: &'a [FaderConfig],
    pub knobs: &'a [KnobConfig],
    pub rollers: &'a [RollerConfig],
}

impl<'a> Controls<'a> {
    pub fn keys(&self) -> impl Iterator<Item = &'a KeyConfig> + use<'a> {
        self.pages.iter().chain(self.folders).flat_map(|p| &p.keys)
    }

    /// Faces of keys and the dial.
    pub fn faces(&self) -> impl Iterator<Item = &'a Face> + use<'a> {
        self.keys().map(|k| &k.face).chain(self.dial.map(|d| &d.face))
    }

    pub fn actions(&self) -> impl Iterator<Item = &'a Action> + use<'a> {
        self.keys()
            .flat_map(|k| [&k.press, &k.release, &k.long_press])
            .chain(self.dial.into_iter().flat_map(|d| [&d.cw, &d.ccw, &d.press, &d.release, &d.long_press]))
            .chain(self.faders.iter().map(|f| &f.change))
            .chain(self.knobs.iter().flat_map(|k| [&k.cw, &k.ccw, &k.press, &k.release]))
            .chain(self.rollers.iter().flat_map(|r| [&r.away, &r.toward]))
            .flatten()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub name: String,
    #[serde(default, rename = "key", skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<KeyConfig>,
}

impl Page {
    pub fn key(&self, index: u8) -> Option<&KeyConfig> {
        self.keys.iter().find(|k| k.index == index)
    }
}

/// Static LED colours. One colour applies to every LED of that module; a list sets them
/// individually (fader: top to bottom, knob: bottom-left, bottom-right, top).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fader: Option<OneOrMany<Color>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<OneOrMany<Color>>,
    /// 0..=100 for every module, or per module (`{ base = 80, knob = 0 }`); 0 turns the LEDs off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<Brightness>,
    /// Knob rings show the volume level of their turn action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob_volume: Option<bool>,
    /// Knob rings change colour while their volume target is muted (default red).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob_mute_red: Option<bool>,
    /// Override the colour used by knob_mute_red.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob_mute_color: Option<Color>,
    /// `[[leds.rule]]`: LEDs that change while a condition holds. A profile's list replaces
    /// the global one; for the same LED a later rule wins.
    #[serde(default, rename = "rule", skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<LedRule>>,
}

/// An LED override while `when` holds. Fields left out keep the LED's own setting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedRule {
    pub when: Condition,
    /// `"base"`, `{ knob = 0 }`, `{ fader = 2 }` or a list of them.
    pub led: OneOrMany<crate::ipc::LedZone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Default `static` when a colour is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<LedEffect>,
    /// 0..=100; 0 turns the LED off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
}

impl LedRule {
    pub fn zones(&self) -> Vec<crate::ipc::LedZone> {
        match &self.led {
            OneOrMany::One(z) => vec![*z],
            OneOrMany::Many(v) => v.clone(),
        }
    }
}

/// An LED effect, as the module runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedEffect {
    Off,
    Static,
    Breathing,
    Strobe,
    Spring,
    Cycling,
    Random,
    Wave,
    Water,
    Rainbow,
}

impl Leds {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Apply the fields `o` sets (brightness per module or LED).
    pub fn overlay(&mut self, o: &Leds) {
        self.base = o.base.or(self.base);
        self.fader = o.fader.clone().or(self.fader.take());
        self.knob = o.knob.clone().or(self.knob.take());
        self.brightness = match (&self.brightness, &o.brightness) {
            (Some(b), Some(over)) => Some(b.overlay(over)),
            (b, over) => over.clone().or(b.clone()),
        };
        self.knob_volume = o.knob_volume.or(self.knob_volume);
        self.knob_mute_red = o.knob_mute_red.or(self.knob_mute_red);
        self.knob_mute_color = o.knob_mute_color.or(self.knob_mute_color);
        self.rules = o.rules.clone().or(self.rules.take());
    }
}

/// LED brightness: one level for every module, or per module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Brightness {
    All(u8),
    Modules(ModuleBrightness),
}

/// Per-module LED brightness: one level for the module or a list per LED (in colour order).
/// A missing module or LED keeps its own effect untouched.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleBrightness {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<OneOrMany<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<OneOrMany<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fader: Option<OneOrMany<u8>>,
}

impl Brightness {
    /// The levels of one LED module (`base`, `knob` or `fader`).
    pub fn of(&self, module: &str) -> Option<OneOrMany<u8>> {
        match self {
            Self::All(b) => Some(OneOrMany::One(*b)),
            Self::Modules(m) => match module {
                "base" => m.base.clone(),
                "knob" => m.knob.clone(),
                "fader" => m.fader.clone(),
                _ => None,
            },
        }
    }

    /// The level of one LED of a module.
    pub fn level(&self, module: &str, index: u8) -> Option<u8> {
        self.of(module)?.get(index as usize)
    }

    /// `over` applied on top of `self`: a single level replaces everything, per-module levels
    /// replace only the modules they name.
    pub fn overlay(&self, over: &Brightness) -> Brightness {
        match over {
            Self::All(_) => over.clone(),
            Self::Modules(_) => {
                let [base, knob, fader] = ["base", "knob", "fader"].map(|k| over.of(k).or(self.of(k)));
                Self::Modules(ModuleBrightness { base, knob, fader })
            }
        }
    }

    fn check(&self) -> Result<()> {
        for (module, leds) in [("base", 1), ("knob", 3), ("fader", 5)] {
            match self.of(module) {
                Some(OneOrMany::Many(v)) if v.len() > leds => bail!("LED brightness: {module} has {leds} LED(s), got {} levels", v.len()),
                Some(OneOrMany::Many(v)) if v.iter().any(|b| *b > 100) => bail!("LED brightness must be 0..=100"),
                Some(OneOrMany::One(b)) if b > 100 => bail!("LED brightness must be 0..=100"),
                _ => {}
            }
        }
        Ok(())
    }
}

/// LCD backlight: one level for keypad and dial, or one each.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Backlight {
    All(u8),
    Modules(ScreenBacklight),
}

/// Per-screen backlight; a missing screen uses the default level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenBacklight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keypad: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<u8>,
}

impl Default for Backlight {
    fn default() -> Self {
        Self::All(default_backlight())
    }
}

impl Backlight {
    /// The level of `keypad` or `dial`.
    pub fn of(&self, screen: &str) -> u8 {
        match self {
            Self::All(b) => *b,
            Self::Modules(m) => match screen {
                "keypad" => m.keypad,
                "dial" => m.dial,
                _ => None,
            }
            .unwrap_or(default_backlight()),
        }
    }
}

/// Base LED colours while a tool reports a status (see `ipc::Status`). The most urgent status
/// of all sources wins; with none, the Base shows its normal colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatusLeds {
    /// Include waiting sessions from connected providers in Base attention.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub source_attention: bool,
    pub enabled: bool,
    /// Something waits for an answer; flashes.
    pub attention: Color,
    /// Finished, waiting for a new prompt.
    pub ready: Color,
    /// Busy.
    pub working: Color,
    /// How session keys are ordered.
    #[serde(skip_serializing_if = "SessionSort::is_default")]
    pub sort: SessionSort,
    /// The Base LED blinks twice in the new setup's colour when the setup changes.
    #[serde(skip_serializing_if = "is_true")]
    pub blink_on_setup: bool,
}

/// The order Claude Code sessions fill the `claude_session` slots in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionSort {
    /// Oldest first, so keys don't move around.
    Started,
    /// Most recent status change first.
    Changed,
    /// Waiting for you first, then ready, then working; most recent change first within each.
    #[default]
    Urgent,
}

impl SessionSort {
    pub const ALL: [SessionSort; 3] = [Self::Started, Self::Changed, Self::Urgent];

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for StatusLeds {
    fn default() -> Self {
        Self {
            enabled: true,
            source_attention: false,
            attention: Color(Rgb::new(0xff, 0x40, 0x00)),
            ready: Color(Rgb::new(0x00, 0xff, 0x40)),
            working: Color(Rgb::new(0x00, 0x60, 0xff)),
            sort: SessionSort::Urgent,
            blink_on_setup: true,
        }
    }
}

impl StatusLeds {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

impl<T: Clone> OneOrMany<T> {
    pub fn get(&self, i: usize) -> Option<T> {
        match self {
            Self::One(v) => Some(v.clone()),
            Self::Many(v) => v.get(i).cloned(),
        }
    }
}

/// Look of a display: background colour, optional picture or animated GIF, optional label,
/// optional live widget.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A built-in icon by its Lucide name (see [`crate::icons`]), drawn in `text_color` when
    /// there is no image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// PNG/JPEG, or a GIF which is animated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<Color>,
    /// Outline for now-playing text over cover art (default black).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget: Option<FaceWidget>,
    /// How the image is placed on the screen (default: fit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<ImageFit>,
    /// Draw the label over the image instead of below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_over_image: Option<bool>,
}

impl Face {
    /// `self` with every field it leaves out taken from `base`.
    pub fn over(&self, base: &Face) -> Face {
        Face {
            label: self.label.clone().or_else(|| base.label.clone()),
            icon: self.icon.clone().or_else(|| base.icon.clone()),
            // An icon of its own replaces the picture underneath, which would hide it.
            image: self.image.clone().or_else(|| base.image.clone().filter(|_| self.icon.is_none())),
            background: self.background.or(base.background),
            text_color: self.text_color.or(base.text_color),
            outline_color: self.outline_color.or(base.outline_color),
            widget: self.widget.clone().or_else(|| base.widget.clone()),
            fit: self.fit.or(base.fit),
            label_over_image: self.label_over_image.or(base.label_over_image),
        }
    }
}

fn face_now(face: &Face, when: Option<&Condition>, active: Option<&Face>, on: impl Fn(&Condition) -> bool) -> Face {
    match (when, active) {
        (Some(w), Some(a)) if on(w) => a.over(face),
        _ => face.clone(),
    }
}

/// When a key's or the dial's `active` face, or an LED rule, applies:
/// `{ muted = { input = "default" } }`, `{ obs = { show = "record" } }`,
/// `{ homeassistant = { entity = "light.desk" } }` or `{ command = "pgrep -x obs" }`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "ConditionRepr", into = "ConditionRepr")]
pub enum Condition {
    /// While an output, input, app or audio group is muted (`{}`: the default output). Apps
    /// count as muted when every stream that matches is muted.
    Muted(AudioTarget),
    /// While an `obs` widget with the same `show` and `name` would light up.
    Obs { show: ObsShow, name: Option<String> },
    /// While a Home Assistant entity is in `state`, or without one, while a `homeassistant`
    /// widget for it would light up (on, open, playing, home, ...).
    HomeAssistant { entity: String, state: Option<String> },
    /// While a shell command exits with 0, checked every [`Condition::COMMAND_EVERY_SECS`].
    Command(String),
}

impl Condition {
    pub const COMMAND_EVERY_SECS: u64 = 2;

    /// Audio groups must exist. An empty command or an OBS input without a name is allowed
    /// (the app saves while it is being filled in) and is never on.
    pub fn validate(&self, groups: &[AudioGroup]) -> Result<()> {
        match self {
            Self::Muted(AudioTarget::Group(g)) if !groups.iter().any(|x| &x.name == g) => bail!("audio group {g:?} does not exist"),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionRepr {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    muted: Option<MutedRepr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    obs: Option<ObsConditionRepr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    homeassistant: Option<HaConditionRepr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MutedRepr {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ObsConditionRepr {
    show: ObsShow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HaConditionRepr {
    entity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state: Option<String>,
}

impl TryFrom<ConditionRepr> for Condition {
    type Error = String;
    fn try_from(r: ConditionRepr) -> Result<Self, String> {
        let muted = r.muted.map(|m| TargetKeys { output: m.output, input: m.input, app: m.app, group: m.group }.try_into().map(Self::Muted));
        let obs = r.obs.map(|o| Ok(Self::Obs { show: o.show, name: o.name.filter(|n| !n.is_empty()) }));
        let ha = r.homeassistant.map(|h| Ok(Self::HomeAssistant { entity: h.entity, state: h.state.filter(|s| !s.is_empty()) }));
        let mut all = [muted, obs, ha, r.command.map(|c| Ok(Self::Command(c)))].into_iter().flatten();
        let first = all.next().ok_or("when: set one of muted, obs, homeassistant and command")?;
        if all.next().is_some() {
            return Err("when: use only one of muted, obs, homeassistant and command".into());
        }
        first
    }
}

impl From<Condition> for ConditionRepr {
    fn from(c: Condition) -> Self {
        match c {
            Condition::Muted(t) => {
                let k = TargetKeys::from(t);
                Self { muted: Some(MutedRepr { output: k.output, input: k.input, app: k.app, group: k.group }), ..Self::default() }
            }
            Condition::Obs { show, name } => Self { obs: Some(ObsConditionRepr { show, name }), ..Self::default() },
            Condition::HomeAssistant { entity, state } => Self { homeassistant: Some(HaConditionRepr { entity, state }), ..Self::default() },
            Condition::Command(c) => Self { command: Some(c), ..Self::default() },
        }
    }
}

/// How a face's image is placed on its screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// Whole image visible.
    #[default]
    Fit,
    /// Cover the screen, cropping.
    Fill,
    /// Unscaled, centred.
    Center,
}

/// A face's live widget: `{ kind = "cpu_usage", refresh = 2 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceWidget {
    #[serde(flatten)]
    pub widget: Widget,
    /// Seconds between updates (default: the widget's own rate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<u16>,
}

impl From<Widget> for FaceWidget {
    fn from(widget: Widget) -> Self {
        Self { widget, refresh: None }
    }
}

impl std::ops::Deref for FaceWidget {
    type Target = Widget;
    fn deref(&self) -> &Widget {
        &self.widget
    }
}

/// Which sessions occupy the slots of a provider widget.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionView {
    #[default]
    All,
    Recent,
    Attention,
}

fn check_session_press(face: &Face, active: Option<&Face>, bound: bool) -> Result<()> {
    if bound && std::iter::once(face).chain(active).any(|f| {
        matches!(f.widget.as_ref().map(|w| &w.widget), Some(Widget::AgentSession { navigate: true, .. }))
    }) {
        bail!("agent_session navigation requires unbound press, release and long press");
    }
    Ok(())
}

/// Live data drawn on a key or the dial.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Widget {
    /// strftime-style format, default `%H:%M`.
    Clock {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    CpuUsage,
    CpuTemp,
    RamUsage,
    GpuUsage,
    GpuTemp,
    /// Default sink volume.
    Volume,
    /// MPRIS: title, artist and cover art of the active player.
    NowPlaying,
    /// The Claude Code session in this slot (0 = the first in `[status] sort` order): its name and status.
    /// Empty slots show the face as configured.
    ClaudeSession {
        #[serde(default)]
        slot: u8,
    },
    /// A session published on the local socket. Navigation is opt-in.
    AgentSession {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instance: Option<String>,
        #[serde(default)]
        view: SessionView,
        #[serde(default)]
        slot: u8,
        #[serde(default)]
        navigate: bool,
    },
    /// OBS Studio state over obs-websocket (see [`ObsShow`]). `name`: a scene or an input.
    Obs {
        show: ObsShow,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A stopwatch, or with `duration` (seconds) a countdown, run by `timer` actions. Widgets
    /// and actions with the same `name` share one timer.
    Timer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<u32>,
    },
    /// A Home Assistant entity's state: lit while on (a light in its own colour), a sensor's
    /// value with its unit. The caption is the entity's friendly name.
    #[serde(rename = "homeassistant")]
    HomeAssistant { entity: String },
    /// A hox-commander session (0 = the first of `view` in `[status] sort` order): its title,
    /// state and machine. `machine`, `project` and `agent` narrow the list (name or id).
    HoxcSession {
        #[serde(default)]
        slot: u8,
        #[serde(default, skip_serializing_if = "HoxcView::is_default")]
        view: HoxcView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    /// A hox-commander account's usage limit: how much of `bucket` is used and when it resets.
    /// `account`: a label or id; the first enabled Claude account when left out.
    HoxcUsage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
        #[serde(default, skip_serializing_if = "HoxcBucket::is_default")]
        bucket: HoxcBucket,
    },
    /// A machine running a hox-commander runner (name or id): online, offline or waking.
    HoxcMachine { machine: String },
}

impl Widget {
    pub const ALL: [Widget; 16] = [
        Widget::Clock { format: None },
        Widget::CpuUsage,
        Widget::CpuTemp,
        Widget::RamUsage,
        Widget::GpuUsage,
        Widget::GpuTemp,
        Widget::Volume,
        Widget::NowPlaying,
        Widget::ClaudeSession { slot: 0 },
        Widget::AgentSession { provider: None, instance: None, view: SessionView::All, slot: 0, navigate: false },
        Widget::Obs { show: ObsShow::Scene, name: None },
        Widget::Timer { name: None, duration: None },
        Widget::HomeAssistant { entity: String::new() },
        Widget::HoxcSession { slot: 0, view: HoxcView::Active, machine: None, project: None, agent: None },
        Widget::HoxcUsage { account: None, bucket: HoxcBucket::FiveHour },
        Widget::HoxcMachine { machine: String::new() },
    ];

    /// A widget that shows hox-commander data.
    pub fn is_hoxc(&self) -> bool {
        matches!(self, Self::HoxcSession { .. } | Self::HoxcUsage { .. } | Self::HoxcMachine { .. })
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Clock { .. } => "Clock",
            Self::CpuUsage => "CPU usage",
            Self::CpuTemp => "CPU temperature",
            Self::RamUsage => "RAM usage",
            Self::GpuUsage => "GPU usage",
            Self::GpuTemp => "GPU temperature",
            Self::Volume => "Volume",
            Self::NowPlaying => "Now playing",
            Self::ClaudeSession { .. } => "Claude Code session",
            Self::AgentSession { .. } => "Agent session",
            Self::Obs { .. } => "OBS",
            Self::Timer { .. } => "Timer",
            Self::HomeAssistant { .. } => "Home Assistant",
            Self::HoxcSession { .. } => "hoxc session",
            Self::HoxcUsage { .. } => "hoxc usage",
            Self::HoxcMachine { .. } => "hoxc machine",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyConfig {
    /// 0..=14, row-major from the top-left.
    pub index: u8,
    #[serde(flatten)]
    pub face: Face,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Action>,
    /// Runs when the key is held for `long_press_ms`. With it set, `press` and `release` wait
    /// for the key to come up and run only if it was let go sooner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press: Option<Action>,
    /// While this holds, the fields `active` sets replace the face's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<Face>,
}

impl KeyConfig {
    pub fn new(index: u8) -> Self {
        Self { index, face: Face::default(), press: None, release: None, long_press: None, when: None, active: None }
    }
}

/// A timer widget with a duration outside what is accepted.
fn bad_countdown(face: &Face) -> bool {
    matches!(face.widget.as_ref().map(|w| &w.widget), Some(Widget::Timer { duration: Some(d), .. }) if *d == 0 || *d > MAX_TIMER_SECS)
}

/// A key on every page (`Config::pinned`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinnedKey {
    #[serde(flatten)]
    pub key: KeyConfig,
    /// Profiles that show their own key there instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except: Vec<String>,
    /// Setups whose profiles all show their own key there instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except_setups: Vec<String>,
}

impl Config {
    /// The key at `index` on a page of `profile`: a pinned key, else the page's own.
    pub fn key<'a>(&'a self, profile: &str, page: &'a Page, index: u8) -> Option<&'a KeyConfig> {
        self.pinned
            .iter()
            .find(|p| p.key.index == index && !p.except.iter().any(|e| e == profile))
            .map(|p| &p.key)
            .or_else(|| page.key(index))
    }
}

// ───────────────────────────── precedence ─────────────────────────────
//
// Which config a control uses, per IA-Precedence (top wins): a live-surface claim (the
// service's business), a pinned key unless the profile or its setup is excluded, the live
// profile if it sets the control, then its `base` profiles, nearest first. Mirrors
// `ownerOf` in app/src/lib/model/precedence.ts; keep the two in step.

/// One control of the hub, for [`Config::source_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlRef {
    Key(u8),
    Dial,
    Knob(u8),
    Fader(u8),
    Roller(Side),
}

/// Which keypad page of a profile is on screen: by position among its pages, or a folder by
/// name. A base profile shows its page at the same position, or its folder of that name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageView<'a> {
    Page(usize),
    Folder(&'a str),
}

/// Where a control's config comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source<'a> {
    /// A pinned key.
    Pinned(&'a PinnedKey),
    /// The profile itself.
    Own(&'a Profile),
    /// A base profile; `via` are the profiles walked, nearest first, ending with it.
    Base { profile: &'a Profile, via: Vec<&'a str> },
    /// Nothing sets it.
    None,
}

impl Face {
    /// Any field set (an empty label counts as unset).
    pub fn is_set(&self) -> bool {
        self.label.as_deref().is_some_and(|l| !l.is_empty())
            || self.icon.is_some()
            || self.image.is_some()
            || self.background.is_some()
            || self.text_color.is_some()
            || self.outline_color.is_some()
            || self.widget.is_some()
            || self.fit.is_some()
            || self.label_over_image.is_some()
    }
}

impl KeyConfig {
    /// Sets anything beyond its index; an entry that does not falls through to the base.
    pub fn is_set(&self) -> bool {
        self.press.is_some() || self.release.is_some() || self.long_press.is_some() || self.face.is_set() || self.when.is_some()
    }

    /// The face to draw: `active` over the face while `when` holds (`on` tells).
    pub fn face_now(&self, on: impl Fn(&Condition) -> bool) -> Face {
        face_now(&self.face, self.when.as_ref(), self.active.as_ref(), on)
    }
}

impl DialConfig {
    pub fn is_set(&self) -> bool {
        self.face.is_set()
            || self.when.is_some()
            || [&self.cw, &self.ccw, &self.press, &self.release, &self.long_press].iter().any(|a| a.is_some())
    }

    /// The face to draw: `active` over the face while `when` holds (`on` tells).
    pub fn face_now(&self, on: impl Fn(&Condition) -> bool) -> Face {
        face_now(&self.face, self.when.as_ref(), self.active.as_ref(), on)
    }
}

impl PinnedKey {
    /// Shown in `profile` while `setup` is active.
    pub fn applies(&self, profile: &str, setup: Option<&str>) -> bool {
        !self.except.iter().any(|e| e == profile) && !setup.is_some_and(|s| self.except_setups.iter().any(|e| e == s))
    }
}

impl Profile {
    /// Page `view` in this profile: the page at that position, or the folder of that name.
    pub fn page_for(&self, view: PageView) -> Option<&Page> {
        match view {
            PageView::Folder(name) => self.folders.iter().find(|f| f.name == name),
            PageView::Page(n) => self.pages.get(n),
        }
    }

    /// Whether this profile sets `ctl` (keys on page `view`).
    fn sets(&self, view: PageView, ctl: ControlRef) -> bool {
        match ctl {
            ControlRef::Key(i) => self.page_for(view).and_then(|p| p.key(i)).is_some_and(KeyConfig::is_set),
            ControlRef::Dial => self.dial.as_ref().is_some_and(DialConfig::is_set),
            ControlRef::Knob(i) => self
                .knobs
                .iter()
                .any(|k| k.index == i && [&k.cw, &k.ccw, &k.press, &k.release].iter().any(|a| a.is_some())),
            ControlRef::Fader(i) => self.faders.iter().any(|f| f.index == i && f.change.is_some()),
            ControlRef::Roller(side) => self.rollers.iter().any(|r| r.side == side && (r.away.is_some() || r.toward.is_some())),
        }
    }
}

impl Config {
    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    /// The base profiles of `profile`, nearest first, stopping at cycles and missing names.
    pub fn bases(&self, profile: &str) -> Vec<&Profile> {
        let mut out: Vec<&Profile> = Vec::new();
        let mut next = self.profile(profile).and_then(|p| p.base.as_deref());
        while let Some(name) = next {
            if name == profile || out.iter().any(|p| p.name == name) {
                break;
            }
            let Some(p) = self.profile(name) else { break };
            out.push(p);
            next = p.base.as_deref();
        }
        out
    }

    /// The pinned key at `index` shown in `profile` while `setup` is active.
    pub fn pinned_at(&self, index: u8, profile: &str, setup: Option<&str>) -> Option<&PinnedKey> {
        self.pinned.iter().find(|p| p.key.index == index && p.applies(profile, setup))
    }

    /// Where control `ctl` of `profile` comes from while `setup` is active, keys on page `view`.
    pub fn source_of<'a>(&'a self, profile: &str, view: PageView, setup: Option<&str>, ctl: ControlRef) -> Source<'a> {
        if let ControlRef::Key(i) = ctl
            && let Some(p) = self.pinned_at(i, profile, setup)
        {
            return Source::Pinned(p);
        }
        let Some(own) = self.profile(profile) else { return Source::None };
        if own.sets(view, ctl) {
            return Source::Own(own);
        }
        let mut via = Vec::new();
        for b in self.bases(profile) {
            via.push(b.name.as_str());
            if b.sets(view, ctl) {
                return Source::Base { profile: b, via };
            }
        }
        Source::None
    }

    /// The profile that supplies `ctl`: the profile itself or a base; `None` for pinned keys
    /// and controls nothing sets.
    fn supplier<'a>(&'a self, profile: &str, view: PageView, setup: Option<&str>, ctl: ControlRef) -> Option<&'a Profile> {
        match self.source_of(profile, view, setup, ctl) {
            Source::Own(p) | Source::Base { profile: p, .. } => Some(p),
            Source::Pinned(_) | Source::None => None,
        }
    }

    /// The key at `index` of `profile` on page `view`: pinned, the profile's own, inherited from
    /// a base, else the page's own (unset) entry.
    pub fn key_at<'a>(&'a self, profile: &str, view: PageView, setup: Option<&str>, index: u8) -> Option<&'a KeyConfig> {
        let ctl = ControlRef::Key(index);
        if let Source::Pinned(p) = self.source_of(profile, view, setup, ctl) {
            return Some(&p.key);
        }
        let p = self.supplier(profile, view, setup, ctl).or_else(|| self.profile(profile))?;
        p.page_for(view)?.key(index)
    }

    /// The section giving module `serial` (of `kind`) its own controls in `profile`: the
    /// profile's, else its nearest base's. `None`: the module shows the profile's controls.
    pub fn module_of(&self, profile: &str, serial: &str, kind: ModuleKind) -> Option<&ModuleConfig> {
        self.profile(profile).into_iter().chain(self.bases(profile)).flat_map(|p| &p.modules).find(|m| m.serial == serial && m.sets(kind))
    }

    /// The dial of `profile`, inherited from a base if it sets none.
    pub fn dial_of(&self, profile: &str) -> Option<&DialConfig> {
        match self.supplier(profile, PageView::Page(0), None, ControlRef::Dial) {
            Some(p) => p.dial.as_ref(),
            None => self.profile(profile)?.dial.as_ref(),
        }
    }

    pub fn knob_of(&self, profile: &str, index: u8) -> Option<&KnobConfig> {
        let p = self.supplier(profile, PageView::Page(0), None, ControlRef::Knob(index)).or_else(|| self.profile(profile))?;
        p.knobs.iter().find(|k| k.index == index)
    }

    pub fn fader_of(&self, profile: &str, index: u8) -> Option<&FaderConfig> {
        let p = self.supplier(profile, PageView::Page(0), None, ControlRef::Fader(index)).or_else(|| self.profile(profile))?;
        p.faders.iter().find(|f| f.index == index)
    }

    pub fn roller_of(&self, profile: &str, side: Side) -> Option<&RollerConfig> {
        let p = self.supplier(profile, PageView::Page(0), None, ControlRef::Roller(side)).or_else(|| self.profile(profile))?;
        p.rollers.iter().find(|r| r.side == side)
    }

    /// Global LED colours with the overrides of `profile`'s bases (farthest first) and then of
    /// `profile` applied per field.
    pub fn leds_of(&self, profile: &str) -> Leds {
        let mut leds = self.leds.clone();
        let chain = self.profile(profile).into_iter().chain(self.bases(profile)).collect::<Vec<_>>();
        for o in chain.iter().rev().filter_map(|p| p.leds.as_ref()) {
            leds.overlay(o);
        }
        leds
    }

    /// LED colours of module `serial` in `profile`: [`Config::leds_of`] with the module's own
    /// sections (of the bases, farthest first, then of the profile) applied per field.
    pub fn leds_for(&self, profile: &str, serial: &str) -> Leds {
        let mut leds = self.leds_of(profile);
        let chain = self.profile(profile).into_iter().chain(self.bases(profile)).collect::<Vec<_>>();
        let own = chain.iter().rev().flat_map(|p| &p.modules).filter(|m| m.serial == serial).filter_map(|m| m.leds.as_ref());
        for o in own {
            leds.overlay(o);
        }
        leds
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialConfig {
    #[serde(flatten)]
    pub face: Face,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cw: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccw: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Action>,
    /// Held down for a while.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press: Option<Action>,
    /// While this holds, the fields `active` sets replace the face's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<Face>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaderConfig {
    /// 0 = top.
    pub index: u8,
    /// Run with `{value}` replaced by the position 0..=100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnobConfig {
    /// 0 = bottom-left, 1 = bottom-right, 2 = top.
    pub index: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cw: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccw: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Action>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollerConfig {
    pub side: Side,
    /// Rolled away from you (towards the keys).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<Action>,
    /// Rolled towards you.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<Action>,
}

/// What an input does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum Action {
    /// Shell command run with `sh -c`. `{value}` is replaced for faders.
    Cmd(String),
    /// Key combination sent through a virtual keyboard, e.g. `"ctrl+shift+m"` or `"playpause"`,
    /// or `{ combo, hold }` to hold it `hold` ms.
    Keys(KeysAction),
    /// Keypad page: `"next"`, `"prev"` or a page name.
    Page(String),
    /// Open a keypad folder by name.
    Folder(String),
    /// Leave the current folder.
    Back(bool),
    /// Switch to a profile by name, or `"next"`, `"prev"`, `"pick"` within the active setup.
    Profile(String),
    /// Switch setup: a setup name, or `"next"`, `"prev"`, `"pick"`.
    Setup(String),
    /// Hybrid setups: pin the live profile (`toggle`) or release the pin.
    Pin(PinAction),
    /// Volume: `"+2"`/`"-2"` change it by percentage points, `"40"` sets it, `"{value}"`
    /// follows a fader. Of the default output, or of `{ level, output | input | app | group }`.
    Volume(VolumeAction),
    /// Mute: `toggle`, `on` or `off`. Of the default output, or of
    /// `{ state, output | input | app | group }`.
    Mute(MuteAction),
    /// Bring up the Claude Code session in this slot (see `Widget::ClaudeSession`).
    Session(u8),
    /// Scroll the Claude Code session keys by a page: `"next"` or `"prev"`.
    Sessions(String),
    /// Control OBS Studio over obs-websocket (see [`ObsAction`] and [`ObsSettings`]).
    Obs(ObsAction),
    /// Media player: `"playpause"`, `"play"`, `"pause"`, `"stop"`, `"next"` or `"prev"`, or
    /// `{ command, player }` to pick the player (see [`MediaAction`]).
    Media(MediaAction),
    /// Stopwatch or countdown: `"toggle"` (start or pause) or `"reset"`, or
    /// `{ command, name }` for a named timer (see `Widget::Timer`).
    Timer(TimerAction),
    /// Control Home Assistant over its websocket API (see [`HaAction`] and [`HaSettings`]).
    HomeAssistant(HaAction),
    /// Drive hox-commander sessions (see [`HoxcAction`] and [`HoxcSettings`]).
    Hoxc(HoxcAction),
}

/// A `keys` action: a combination tapped (`"ctrl+c"`, `"o@700"`) or held (`{ combo, hold }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeysAction {
    Tap(String),
    Hold(KeysHold),
}

/// `keys` as a table: `combo` held for `hold` ms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeysHold {
    pub combo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
}

/// An `obs` action: one request to OBS Studio over obs-websocket 5 (OBS 28 or newer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum ObsAction {
    /// Switch the program scene to this scene.
    Scene(String),
    /// Step through the scene list: `"next"` or `"prev"` (wraps around).
    Scenes(String),
    Record(ObsRecord),
    Stream(ObsSwitch),
    Replay(ObsReplay),
    Virtualcam(ObsSwitch),
    /// Mute an audio input (`Mic/Aux`, a source name).
    Mute(ObsMute),
    /// Volume of an audio input, as OBS's mixer slider shows it.
    Volume(ObsVolume),
    /// Show or hide a source in a scene.
    Source(ObsSource),
    /// Trigger an OBS hotkey by its internal name, e.g. `"OBSBasic.Screenshot"`.
    Hotkey(String),
}

impl ObsAction {
    /// Names must be set, steps and levels must parse.
    pub fn validate(&self) -> Result<()> {
        let named = |what: &str, name: &str| {
            if name.trim().is_empty() {
                bail!("obs {what}: the name is empty");
            }
            Ok(())
        };
        match self {
            Self::Scene(s) => named("scene", s),
            Self::Scenes(d) if d != "next" && d != "prev" => bail!("obs scenes {d:?} must be \"next\" or \"prev\""),
            Self::Mute(m) => named("mute", &m.input),
            Self::Volume(v) => {
                named("volume", &v.input)?;
                if VolumeChange::parse(&v.level, None).is_none() {
                    bail!("obs volume {:?} must be like \"+2\", \"-2\", \"40\" or \"{{value}}\"", v.level);
                }
                Ok(())
            }
            Self::Source(s) => named("source", &s.name),
            Self::Hotkey(h) => named("hotkey", h),
            _ => Ok(()),
        }
    }
}

/// Start, stop or toggle an output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsSwitch {
    #[default]
    Toggle,
    Start,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsRecord {
    Toggle,
    Start,
    Stop,
    /// Pause or resume a running recording.
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsReplay {
    Toggle,
    Start,
    Stop,
    /// Save the replay buffer.
    Save,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObsMute {
    pub input: String,
    #[serde(default = "mute_toggle", skip_serializing_if = "is_mute_toggle")]
    pub state: Mute,
}

fn mute_toggle() -> Mute {
    Mute::Toggle
}

fn is_mute_toggle(m: &Mute) -> bool {
    *m == Mute::Toggle
}

/// `level` as for `volume`: `"+2"`/`"-2"`, `"40"` or `"{value}"` (a fader).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObsVolume {
    pub input: String,
    pub level: String,
}

/// A source (scene item) by name, in `scene` or else the current program scene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObsSource {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// `toggle`, `on` (show) or `off` (hide).
    #[serde(default = "mute_toggle", skip_serializing_if = "is_mute_toggle")]
    pub state: Mute,
}

/// What an `obs` widget shows. All but `scene` without a name light up while their state is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsShow {
    /// The program scene's name; with `name`, lit while that scene is live.
    Scene,
    /// Lit with the recording time while recording.
    Record,
    /// Lit with the stream time while live.
    Stream,
    Replay,
    Virtualcam,
    /// Lit while the input `name` is muted.
    Mute,
}

/// Where OBS's websocket server listens (OBS: Tools → WebSocket Server Settings).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObsSettings {
    /// Default `ws://127.0.0.1:4455`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The server password, if authentication is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

impl ObsSettings {
    pub const DEFAULT_URL: &str = "ws://127.0.0.1:4455";

    pub fn is_empty(&self) -> bool {
        self.url.is_none() && self.password.is_none()
    }

    pub fn url(&self) -> &str {
        self.url.as_deref().filter(|u| !u.trim().is_empty()).unwrap_or(Self::DEFAULT_URL)
    }
}

/// How long `long_press` waits when `long_press_ms` is unset.
pub const LONG_PRESS_MS: u64 = 600;
/// What `long_press_ms` accepts.
pub const LONG_PRESS_RANGE_MS: std::ops::RangeInclusive<u64> = 200..=5000;
/// A `homeassistant` action: one service call to Home Assistant over its websocket API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum HaAction {
    /// Toggle an entity (`homeassistant.toggle`): a light, switch, fan, cover, script, ...
    Toggle(String),
    /// Turn an entity on (`homeassistant.turn_on`); also activates scenes and runs scripts.
    TurnOn(String),
    /// Turn an entity off (`homeassistant.turn_off`).
    TurnOff(String),
    /// A light's brightness: `"+10"`/`"-10"` steps, `"40"` sets it, `"{value}"` follows a fader.
    Brightness(HaLevel),
    /// A media player's volume, with `level` as for `brightness`.
    Volume(HaLevel),
    /// A cover's position (blinds, shades, garage doors): 100 is open, 0 closed; `level` as
    /// for `brightness`.
    Position(HaLevel),
    /// Stop a moving cover (`cover.stop_cover`).
    Stop(String),
    /// Any service, e.g. `{ service = "media_player.media_next_track", entity = "media_player.tv" }`.
    Call(HaCall),
}

impl HaAction {
    /// Entities and services must look like `domain.name`, levels must parse.
    pub fn validate(&self) -> Result<()> {
        let entity = |what: &str, e: &str| {
            if !is_ha_id(e) {
                bail!("homeassistant {what}: {e:?} is not an entity id like \"light.desk\"");
            }
            Ok(())
        };
        let level = |what: &str, l: &HaLevel| {
            entity(what, &l.entity)?;
            if VolumeChange::parse(&l.level, None).is_none() {
                bail!("homeassistant {what} {:?} must be like \"+10\", \"-10\", \"40\" or \"{{value}}\"", l.level);
            }
            Ok(())
        };
        match self {
            Self::Toggle(e) => entity("toggle", e),
            Self::TurnOn(e) => entity("turn_on", e),
            Self::TurnOff(e) => entity("turn_off", e),
            Self::Brightness(l) => level("brightness", l),
            Self::Volume(l) => level("volume", l),
            Self::Position(l) => level("position", l),
            Self::Stop(e) => entity("stop", e),
            Self::Call(c) => {
                if !is_ha_id(&c.service) {
                    bail!("homeassistant call: {:?} is not a service like \"light.turn_on\"", c.service);
                }
                match &c.entity {
                    Some(e) => entity("call", e),
                    None => Ok(()),
                }
            }
        }
    }
}

/// `domain.object_id`: Home Assistant entity ids and services.
fn is_ha_id(s: &str) -> bool {
    let Some((domain, rest)) = s.split_once('.') else { return false };
    let ok = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok(domain) && ok(rest)
}

/// An entity and a `level` as for `volume`: `"+10"`/`"-10"`, `"40"` or `"{value}"` (a fader).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HaLevel {
    pub entity: String,
    pub level: String,
}

/// A service call: `service` is `domain.service`; `data` goes into the call as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HaCall {
    pub service: String,
    /// The target entity, if the service takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Where Home Assistant listens, and a long-lived access token (Profile → Security).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HaSettings {
    /// Home Assistant's address: `http://host:8123` or the websocket URL
    /// `ws://host:8123/api/websocket`. Default `http://homeassistant.local:8123`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl HaSettings {
    pub const DEFAULT_URL: &str = "http://homeassistant.local:8123";

    pub fn is_empty(&self) -> bool {
        self.url.is_none() && self.token.is_none()
    }

    /// The websocket URL: `http(s)://` becomes `ws(s)://`, and `/api/websocket` is added to
    /// an address without a path.
    pub fn ws_url(&self) -> String {
        let url = self.url.as_deref().map(str::trim).filter(|u| !u.is_empty()).unwrap_or(Self::DEFAULT_URL);
        let url = url.trim_end_matches('/');
        let (scheme, rest) = match url.split_once("://") {
            Some(("http", r)) => ("ws", r),
            Some(("https", r)) => ("wss", r),
            Some((s, r)) => (s, r),
            None => ("ws", url),
        };
        if rest.contains('/') { format!("{scheme}://{rest}") } else { format!("{scheme}://{rest}/api/websocket") }
    }
}

/// hox-commander's hub. Sessions, approvals and usage come from its REST and event APIs; the
/// hub knows this machine by its Tailscale identity, so no token is stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoxcSettings {
    /// The hub's address, `https://host`. Default: `HOXC_HUB_URL`, else the `hub_url` of
    /// hox-commander's own desktop or runner config on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The hub's PIN, when it asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Show permission prompts and questions on the keys and the dial as they come (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popup: Option<bool>,
    /// Count hox-commander sessions in the Base status light (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<bool>,
}

impl HoxcSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn popup(&self) -> bool {
        self.popup.unwrap_or(true)
    }

    pub fn status(&self) -> bool {
        self.status.unwrap_or(true)
    }
}

/// Which hox-commander sessions fill the slots of `hoxc_session` widgets.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoxcView {
    /// Live sessions: starting, working, waiting for you, limited or waking their machine.
    #[default]
    Active,
    /// Sessions that wait for an answer: a permission, a question or a usage limit.
    Attention,
    /// Live sessions with messages you have not read.
    Unread,
    /// Sessions pinned in hox-commander.
    Pinned,
    /// Every session that is not archived, most recently active first.
    Recent,
}

impl HoxcView {
    pub const ALL: [HoxcView; 5] = [Self::Active, Self::Attention, Self::Unread, Self::Pinned, Self::Recent];

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A usage limit window of an account.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoxcBucket {
    #[default]
    FiveHour,
    SevenDay,
}

impl HoxcBucket {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The bucket's key in hox-commander's account usage.
    pub fn key(&self) -> &'static str {
        match self {
            Self::FiveHour => "five_hour",
            Self::SevenDay => "seven_day",
        }
    }
}

/// What a `hoxc` action does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoxcVerb {
    /// Open the session in the hox-commander desktop app (or the browser).
    Open,
    /// Mark the session read.
    Read,
    /// Stop the current turn.
    Interrupt,
    /// End the session's process.
    Stop,
    /// Start a stopped session again.
    Resume,
    Archive,
    /// Allow the session's oldest permission prompt.
    Allow,
    /// Deny it.
    Deny,
    /// Send `text` as a message to the session.
    Send,
    /// Start a session in `project`, optionally on `machine` with `agent`, `model` and `text` as
    /// its first message.
    New,
    /// Scroll the `hoxc_session` keys a page.
    Next,
    Prev,
    /// Wake `machine`.
    Wake,
    /// A session stopped at its usage limit: switch it to the next account.
    Switch,
    /// A session stopped at its usage limit: wait for the limit to reset.
    Wait,
    /// Show the prompts dismissed from the keypad again.
    Review,
}

impl HoxcVerb {
    pub const ALL: [HoxcVerb; 16] = [
        Self::Open, Self::Read, Self::Interrupt, Self::Stop, Self::Resume, Self::Archive, Self::Allow, Self::Deny,
        Self::Send, Self::New, Self::Next, Self::Prev, Self::Wake, Self::Switch, Self::Wait, Self::Review,
    ];

    /// Whether it acts on one session (`session`).
    pub fn takes_session(&self) -> bool {
        !matches!(self, Self::New | Self::Next | Self::Prev | Self::Wake | Self::Review)
    }
}

/// A `hoxc` action, e.g. `{ do = "allow" }` on a `hoxc_session` key or
/// `{ do = "new", project = "openmasterhub", text = "Run the tests" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoxcAction {
    #[serde(rename = "do")]
    pub verb: HoxcVerb,
    /// Which session: left out, the one shown on the key or dial the action is bound to (else
    /// the first that needs you); `"attention"`, the first that needs you; or a session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// `send`: the message; `new`: the first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// `new`: a project name or id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// `new`, `wake`: a machine name or id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// `new`: `claude`, `codex` or `opencode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// `new`: the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The agents hox-commander can start.
pub const HOXC_AGENTS: [&str; 3] = ["claude", "codex", "opencode"];
/// The longest `send` text accepted (the keypad is for short replies).
pub const HOXC_MAX_TEXT: usize = 4000;

impl HoxcAction {
    pub fn new(verb: HoxcVerb) -> Self {
        Self { verb, session: None, text: None, project: None, machine: None, agent: None, model: None }
    }

    /// Each verb takes only its own fields, and needs the ones it cannot do without.
    pub fn validate(&self) -> Result<()> {
        let v = serde_json::to_value(self.verb).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        let set = |o: &Option<String>| o.as_deref().is_some_and(|s| !s.trim().is_empty());
        let given = |o: &Option<String>| o.is_some();
        if given(&self.session) && !self.verb.takes_session() {
            bail!("hoxc {v}: takes no session");
        }
        if self.session.as_deref().is_some_and(|s| s.trim().is_empty()) {
            bail!("hoxc {v}: the session is empty");
        }
        let text_ok = matches!(self.verb, HoxcVerb::Send | HoxcVerb::New);
        if given(&self.text) && !text_ok {
            bail!("hoxc {v}: takes no text");
        }
        if self.text.as_deref().is_some_and(|t| t.chars().count() > HOXC_MAX_TEXT) {
            bail!("hoxc {v}: the text is longer than {HOXC_MAX_TEXT} characters");
        }
        let new = self.verb == HoxcVerb::New;
        if (given(&self.project) || given(&self.agent) || given(&self.model)) && !new {
            bail!("hoxc {v}: project, agent and model are for \"new\"");
        }
        if given(&self.machine) && !matches!(self.verb, HoxcVerb::New | HoxcVerb::Wake) {
            bail!("hoxc {v}: machine is for \"new\" and \"wake\"");
        }
        match self.verb {
            HoxcVerb::Send if !set(&self.text) => bail!("hoxc send: the text is empty"),
            HoxcVerb::New if !set(&self.project) => bail!("hoxc new: name a project"),
            HoxcVerb::Wake if !set(&self.machine) => bail!("hoxc wake: name a machine"),
            _ => {}
        }
        if let Some(a) = &self.agent
            && !HOXC_AGENTS.contains(&a.as_str())
        {
            bail!("hoxc new: agent {a:?} must be one of {}", HOXC_AGENTS.join(", "));
        }
        Ok(())
    }
}

/// The longest `keys` hold accepted (ms): the service waits it out on its actions thread.
pub const MAX_HOLD_MS: u64 = 3000;

/// Split `combo` or `combo@ms` into the key names and the hold in ms (0 for a tap), checking
/// the hold against [`MAX_HOLD_MS`]. Key names are not checked here (the service does that).
pub fn split_hold(combo: &str) -> Result<(&str, u64)> {
    let Some((keys, ms)) = combo.rsplit_once('@') else { return Ok((combo, 0)) };
    let ms: u64 = ms.trim().parse().map_err(|_| anyhow!("bad hold time in {combo:?}"))?;
    if ms > MAX_HOLD_MS {
        bail!("hold of {ms} ms in {combo:?} is over {MAX_HOLD_MS} ms");
    }
    Ok((keys, ms))
}

impl KeysAction {
    /// The combination in the keyboard's `combo` / `combo@ms` syntax.
    pub fn combo(&self) -> String {
        match self {
            Self::Tap(c) => c.clone(),
            Self::Hold(KeysHold { combo, hold: Some(ms) }) => format!("{combo}@{ms}"),
            Self::Hold(KeysHold { combo, hold: None }) => combo.clone(),
        }
    }
}

impl From<&str> for KeysAction {
    fn from(combo: &str) -> Self {
        Self::Tap(combo.to_owned())
    }
}

impl From<String> for KeysAction {
    fn from(combo: String) -> Self {
        Self::Tap(combo)
    }
}

/// What a `timer` action does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerCommand {
    /// Start, or pause a running timer. A finished countdown goes back to its full time.
    Toggle,
    /// Stop and go back to the start.
    Reset,
}

/// A `timer` action: a command for the timer called `name` (none: the unnamed one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "TimerRepr", into = "TimerRepr")]
pub struct TimerAction {
    pub command: TimerCommand,
    pub name: Option<String>,
}

impl From<TimerCommand> for TimerAction {
    fn from(command: TimerCommand) -> Self {
        Self { command, name: None }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum TimerRepr {
    Short(TimerCommand),
    Long(TimerTable),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TimerTable {
    command: TimerCommand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

impl From<TimerRepr> for TimerAction {
    fn from(r: TimerRepr) -> Self {
        match r {
            TimerRepr::Short(command) => command.into(),
            TimerRepr::Long(t) => Self { command: t.command, name: t.name },
        }
    }
}

impl From<TimerAction> for TimerRepr {
    fn from(a: TimerAction) -> Self {
        match a.name {
            None => Self::Short(a.command),
            name => Self::Long(TimerTable { command: a.command, name }),
        }
    }
}

/// The longest countdown, seconds (99:59:59).
pub const MAX_TIMER_SECS: u32 = 359_999;

/// A `pin` action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinAction {
    /// Pin the live profile, or release the pin.
    Toggle,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mute {
    Toggle,
    On,
    Off,
}

/// What a `volume` or `mute` action applies to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum AudioTarget {
    /// The default output device.
    #[default]
    Output,
    /// An output device by name or description (case-insensitive, `*` wildcards).
    OutputDevice(String),
    /// The default input device (microphone).
    Input,
    /// An input device by name or description (case-insensitive, `*` wildcards).
    InputDevice(String),
    /// Apps playing audio, by program or app name (case-insensitive, `*` wildcards, `.exe`
    /// optional), e.g. `"discord"`.
    App(String),
    /// A named `[[audio_group]]`.
    Group(String),
}

/// A `volume` action: the change (`"+2"`, `"40"`, `"{value}"`) and what it applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "VolumeRepr", into = "VolumeRepr")]
pub struct VolumeAction {
    pub level: String,
    pub target: AudioTarget,
}

/// A `mute` action: the new state and what it applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "MuteRepr", into = "MuteRepr")]
pub struct MuteAction {
    pub state: Mute,
    pub target: AudioTarget,
}

impl From<&str> for VolumeAction {
    fn from(level: &str) -> Self {
        Self { level: level.to_owned(), target: AudioTarget::Output }
    }
}

impl From<Mute> for MuteAction {
    fn from(state: Mute) -> Self {
        Self { state, target: AudioTarget::Output }
    }
}

/// The target keys of a volume or mute table; exactly one may be set.
#[derive(Debug, Clone, Default)]
struct TargetKeys {
    output: Option<String>,
    input: Option<String>,
    app: Option<String>,
    group: Option<String>,
}

impl TryFrom<TargetKeys> for AudioTarget {
    type Error = String;
    fn try_from(t: TargetKeys) -> Result<Self, String> {
        let device = |d: String, default, named: fn(String) -> AudioTarget| {
            if d.is_empty() || d.eq_ignore_ascii_case("default") { default } else { named(d) }
        };
        let mut targets = [
            t.output.map(|d| device(d, AudioTarget::Output, AudioTarget::OutputDevice)),
            t.input.map(|d| device(d, AudioTarget::Input, AudioTarget::InputDevice)),
            t.app.map(AudioTarget::App),
            t.group.map(AudioTarget::Group),
        ]
        .into_iter()
        .flatten();
        let target = targets.next().unwrap_or_default();
        if targets.next().is_some() {
            return Err("use only one of output, input, app and group".into());
        }
        Ok(target)
    }
}

impl From<AudioTarget> for TargetKeys {
    fn from(t: AudioTarget) -> Self {
        let mut k = Self::default();
        match t {
            AudioTarget::Output => k.output = Some("default".into()),
            AudioTarget::OutputDevice(d) => k.output = Some(d),
            AudioTarget::Input => k.input = Some("default".into()),
            AudioTarget::InputDevice(d) => k.input = Some(d),
            AudioTarget::App(a) => k.app = Some(a),
            AudioTarget::Group(g) => k.group = Some(g),
        }
        k
    }
}

/// TOML/JSON shapes of volume and mute actions: the bare value for the default output, else
/// a table with the value and one target key.
macro_rules! target_repr {
    ($repr:ident, $table:ident, $action:ident, $field:ident: $ty:ty) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(untagged)]
        enum $repr {
            Short($ty),
            Long($table),
        }

        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $table {
            $field: $ty,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            output: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            input: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            app: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            group: Option<String>,
        }

        impl TryFrom<$repr> for $action {
            type Error = String;
            fn try_from(r: $repr) -> Result<Self, String> {
                Ok(match r {
                    $repr::Short($field) => Self { $field, target: AudioTarget::Output },
                    $repr::Long(t) => {
                        let keys = TargetKeys { output: t.output, input: t.input, app: t.app, group: t.group };
                        Self { $field: t.$field, target: keys.try_into()? }
                    }
                })
            }
        }

        impl From<$action> for $repr {
            fn from(a: $action) -> Self {
                if a.target == AudioTarget::Output {
                    return Self::Short(a.$field);
                }
                let k = TargetKeys::from(a.target);
                Self::Long($table { $field: a.$field, output: k.output, input: k.input, app: k.app, group: k.group })
            }
        }
    };
}

target_repr!(VolumeRepr, VolumeTable, VolumeAction, level: String);
target_repr!(MuteRepr, MuteTable, MuteAction, state: Mute);

/// What a `media` action asks the player to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaCommand {
    Playpause,
    Play,
    Pause,
    Stop,
    Next,
    Prev,
}

/// A `media` action: a command for a media player. On Linux it goes to the player over MPRIS
/// (D-Bus), so it needs no `playerctl` and no compositor binding for the media keys. Without
/// `player` it goes to the player that is playing, else a paused one, else a stopped one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "MediaRepr", into = "MediaRepr")]
pub struct MediaAction {
    pub command: MediaCommand,
    /// The player (Linux only), case-insensitive with `*` wildcards: its MPRIS name, whole
    /// (`firefox.instance_1_84`, a leading `org.mpris.MediaPlayer2.` is dropped) or its first
    /// part (`spotify`, `firefox`), or, when no player's name matches, its display name
    /// (`Mozilla Firefox`).
    pub player: Option<String>,
}

impl From<MediaCommand> for MediaAction {
    fn from(command: MediaCommand) -> Self {
        Self { command, player: None }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum MediaRepr {
    Short(MediaCommand),
    Long(MediaTable),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaTable {
    command: MediaCommand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    player: Option<String>,
}

impl TryFrom<MediaRepr> for MediaAction {
    type Error = String;
    fn try_from(r: MediaRepr) -> Result<Self, String> {
        Ok(match r {
            MediaRepr::Short(command) => command.into(),
            MediaRepr::Long(t) => {
                let player = t.player.map(|p| {
                    let p = p.trim();
                    p.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(p).to_owned()
                });
                if player.as_deref().is_some_and(str::is_empty) {
                    return Err("media: player must not be empty".into());
                }
                Self { command: t.command, player }
            }
        })
    }
}

impl From<MediaAction> for MediaRepr {
    fn from(a: MediaAction) -> Self {
        match a.player {
            None => Self::Short(a.command),
            player => Self::Long(MediaTable { command: a.command, player }),
        }
    }
}

/// Apps whose volume one fader or knob controls together, e.g. all games.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioGroup {
    pub name: String,
    /// Program or app names, as for `app` targets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// Also every program started by Steam (games and Proton).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steam: bool,
}

/// A parsed `volume` action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeChange {
    /// Change by percentage points.
    By(i32),
    /// Set to a percentage.
    To(u8),
}

impl VolumeChange {
    /// Parse a `volume` action, with `value` (a fader position) substituted for `{value}`.
    pub fn parse(s: &str, value: Option<u8>) -> Option<Self> {
        let s = s.trim().replace("{value}", &value.unwrap_or(0).to_string());
        if let Some(n) = s.strip_prefix('+') {
            return Some(Self::By(n.trim().parse().ok()?));
        }
        if let Some(n) = s.strip_prefix('-') {
            return Some(Self::By(-n.trim().parse::<i32>().ok()?));
        }
        s.parse::<u8>().ok().filter(|v| *v <= 100).map(Self::To)
    }

    /// The new level (0.0..=1.0) from the current one.
    pub fn apply(self, current: f32) -> f32 {
        match self {
            Self::By(d) => (current + d as f32 / 100.0).clamp(0.0, 1.0),
            Self::To(v) => v as f32 / 100.0,
        }
    }
}

/// `"#rrggbb"`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub Rgb);

impl Color {
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0.r, self.0.g, self.0.b)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let h = s.strip_prefix('#')?;
        if h.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Color(Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8)))
    }
}

impl Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("invalid colour {s:?}, expected #rrggbb")))
    }
}

impl Config {
    /// Parse and validate, resolving relative paths against `base_dir`.
    pub fn parse(text: &str, base_dir: &Path) -> Result<Self> {
        let cfg = Self::parse_unchecked(text, base_dir)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Parse without [`Config::validate`], e.g. profiles imported from a file that refer to
    /// profiles or groups only the target config has.
    pub fn parse_unchecked(text: &str, base_dir: &Path) -> Result<Self> {
        let mut cfg: Config = toml::from_str(text)?;
        for profile in &mut cfg.profiles {
            let own = profile.pages.iter_mut().chain(profile.folders.iter_mut()).flat_map(|p| p.keys.iter_mut().map(|k| &mut k.face));
            let own = own.chain(profile.dial.iter_mut().map(|d| &mut d.face));
            let modules = profile.modules.iter_mut().flat_map(|m| {
                let keys = m.pages.iter_mut().chain(m.folders.iter_mut()).flat_map(|p| p.keys.iter_mut().map(|k| &mut k.face));
                keys.chain(m.dial.iter_mut().map(|d| &mut d.face))
            });
            for face in own.chain(modules) {
                if let Some(img) = &mut face.image {
                    *img = expand(base_dir, img);
                }
            }
        }
        for p in &mut cfg.pinned {
            if let Some(img) = &mut p.key.face.image {
                *img = expand(base_dir, img);
            }
        }
        if let Some(font) = &mut cfg.font {
            *font = expand(base_dir, font);
        }
        Ok(cfg)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text, path.parent().unwrap_or(Path::new("."))).with_context(|| format!("in {}", path.display()))
    }

    pub fn to_toml(&self) -> Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Write atomically (temp file + rename), creating the directory if needed.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, self.to_toml()?).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
    }

    pub fn validate(&self) -> Result<()> {
        if ["keypad", "dial"].iter().any(|s| self.backlight.of(s) > 100) {
            bail!("backlight must be 0..=100");
        }
        for leds in self.led_sets() {
            if let Some(b) = &leds.brightness {
                b.check()?;
            }
            for r in leds.rules.iter().flatten() {
                r.when.validate(&self.audio_groups)?;
                if r.brightness.is_some_and(|b| b > 100) {
                    bail!("LED rule: brightness must be 0..=100");
                }
                for z in r.zones() {
                    match z {
                        crate::ipc::LedZone::Knob(i) if i > 2 => bail!("LED rule: knob {i} out of range 0..=2"),
                        crate::ipc::LedZone::Fader(i) if i > 4 => bail!("LED rule: fader {i} out of range 0..=4"),
                        _ => {}
                    }
                }
            }
        }
        let states = self
            .profiles
            .iter()
            .flat_map(|p| {
                p.control_sets().flat_map(move |c| {
                    let keys = c.keys().map(move |k| (p.name.clone(), &k.when, &k.active));
                    keys.chain(c.dial.map(move |d| (p.name.clone(), &d.when, &d.active)))
                })
            })
            .chain(self.pinned.iter().map(|p| ("pinned key".to_owned(), &p.key.when, &p.key.active)));
        for (owner, when, active) in states {
            if let Some(w) = when {
                w.validate(&self.audio_groups).with_context(|| owner.clone())?;
            }
            if active.is_some() && when.is_none() {
                bail!("{owner}: an active face needs a when condition");
            }
            if active.as_ref().and_then(|a| a.widget.as_ref()).is_some_and(|w| w.refresh == Some(0)) {
                bail!("{owner}: widget refresh must be at least 1 second");
            }
        }
        let mut names = std::collections::HashSet::new();
        for p in &self.profiles {
            if !names.insert(p.name.as_str()) {
                bail!("profile {:?} defined twice", p.name);
            }
            let mut serials = std::collections::HashSet::new();
            if let Some(m) = p.modules.iter().find(|m| !serials.insert(m.serial.as_str())) {
                bail!("{}: module {:?} configured twice", p.name, m.serial);
            }
            let own = p.control_sets().next().expect("a profile has its own controls");
            for (i, set) in p.control_sets().enumerate() {
                let who = match i {
                    0 => p.name.clone(),
                    i => format!("{} (module {})", p.name, p.modules[i - 1].name.as_deref().unwrap_or(&p.modules[i - 1].serial)),
                };
                if let Some(d) = set.dial {
                    check_session_press(&d.face, d.active.as_ref(), d.press.is_some() || d.release.is_some() || d.long_press.is_some())?;
                }
                for page in set.pages.iter().chain(set.folders) {
                    let mut seen = [false; 15];
                    for k in &page.keys {
                        check_session_press(&k.face, k.active.as_ref(), k.press.is_some() || k.release.is_some() || k.long_press.is_some())?;
                        if k.index > 14 {
                            bail!("{who}/{}: key index {} out of range 0..=14", page.name, k.index);
                        }
                        if std::mem::replace(&mut seen[k.index as usize], true) {
                            bail!("{who}/{}: key {} configured twice", page.name, k.index);
                        }
                    }
                }
                if let Some(f) = set.faders.iter().find(|f| f.index > 4) {
                    bail!("{who}: fader index {} out of range 0..=4", f.index);
                }
                if let Some(f) = set.faders.iter().find(|f| matches!(f.change, Some(Action::Media(_)))) {
                    bail!("{who}: fader {}: a media action would run on every step of a drag; use a key, knob, roller or the dial", f.index);
                }
                if let Some(k) = set.knobs.iter().find(|k| k.index > 2) {
                    bail!("{who}: knob index {} out of range 0..=2", k.index);
                }
                // Page actions of a module with its own pages go to those; others to the profile's.
                let nav = if set.pages.is_empty() && set.folders.is_empty() { own } else { set };
                for action in set.actions() {
                    match action {
                        Action::Folder(f) if !nav.folders.iter().any(|x| &x.name == f) => {
                            bail!("{who}: folder {f:?} does not exist")
                        }
                        Action::Page(pg)
                            if pg != "next" && pg != "prev" && !nav.pages.iter().any(|x| &x.name == pg) =>
                        {
                            bail!("{who}: page {pg:?} does not exist")
                        }
                        Action::Volume(v) if VolumeChange::parse(&v.level, None).is_none() => {
                            bail!("{who}: volume {:?} must be like \"+2\", \"-2\", \"40\" or \"{{value}}\"", v.level)
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut groups = std::collections::HashSet::new();
        for g in &self.audio_groups {
            if !groups.insert(g.name.as_str()) {
                bail!("audio group {:?} defined twice", g.name);
            }
        }
        let mut pinned = std::collections::HashSet::new();
        for p in &self.pinned {
            let k = &p.key;
            check_session_press(&k.face, k.active.as_ref(), k.press.is_some() || k.release.is_some() || k.long_press.is_some())?;
            if p.key.index > 14 {
                bail!("pinned key index {} out of range 0..=14", p.key.index);
            }
            if !pinned.insert(p.key.index) {
                bail!("pinned key {} configured twice", p.key.index);
            }
            if let Some(e) = p.except.iter().find(|e| !self.profiles.iter().any(|x| &x.name == *e)) {
                bail!("pinned key {}: profile {e:?} does not exist", p.key.index);
            }
            for action in [&p.key.press, &p.key.release, &p.key.long_press].into_iter().flatten() {
                if matches!(action, Action::Folder(_) | Action::Page(_)) {
                    bail!("pinned key {}: folder and page actions differ per profile; use profile, back or session", p.key.index);
                }
            }
        }
        let pinned_actions = self.pinned.iter().flat_map(|p| [&p.key.press, &p.key.release, &p.key.long_press]).flatten();
        let setups = self.effective_setups();
        for action in self.profiles.iter().flat_map(Profile::actions).chain(pinned_actions) {
            if let Action::Profile(name) = action
                && !is_step(name)
                && !self.profiles.iter().any(|p| &p.name == name)
            {
                bail!("profile {name:?} does not exist");
            }
            if let Action::Setup(name) = action
                && !is_step(name)
                && !setups.iter().any(|s| &s.name == name)
            {
                bail!("setup {name:?} does not exist");
            }
            if let Action::Sessions(d) = action
                && d != "next"
                && d != "prev"
            {
                bail!("sessions {d:?} must be \"next\" or \"prev\"");
            }
            if let Action::Obs(o) = action {
                o.validate()?;
            }
            if let Action::HomeAssistant(h) = action {
                h.validate()?;
            }
            if let Action::Hoxc(h) = action {
                h.validate()?;
            }
            let target = match action {
                Action::Volume(v) => &v.target,
                Action::Mute(m) => &m.target,
                _ => continue,
            };
            if let AudioTarget::Group(g) = target
                && !groups.contains(g.as_str())
            {
                bail!("audio group {g:?} does not exist");
            }
        }
        if let Some(ms) = self.long_press_ms
            && !LONG_PRESS_RANGE_MS.contains(&ms)
        {
            bail!("long_press_ms {ms} out of range {}..={}", LONG_PRESS_RANGE_MS.start(), LONG_PRESS_RANGE_MS.end());
        }
        self.validate_setups()?;
        for p in &self.pinned {
            if let Some(s) = p.except_setups.iter().find(|s| !setups.iter().any(|x| &x.name == *s)) {
                bail!("pinned key {}: setup {s:?} does not exist", p.key.index);
            }
        }
        for p in &self.profiles {
            let mut faces = p.control_sets().flat_map(|c| c.faces());
            if faces.any(|f| f.widget.as_ref().is_some_and(|w| w.refresh == Some(0))) {
                bail!("{}: widget refresh must be at least 1 second", p.name);
            }
            if p.control_sets().flat_map(|c| c.faces()).any(bad_countdown) {
                bail!("{}: timer duration must be 1..={MAX_TIMER_SECS} seconds", p.name);
            }
        }
        if self.pinned.iter().filter_map(|p| p.key.face.widget.as_ref()).any(|w| w.refresh == Some(0)) {
            bail!("pinned key: widget refresh must be at least 1 second");
        }
        if self.pinned.iter().map(|p| &p.key.face).any(bad_countdown) {
            bail!("pinned key: timer duration must be 1..={MAX_TIMER_SECS} seconds");
        }
        Ok(())
    }

    /// Every `icon` names a built-in one. Kept apart from [`Config::validate`], as
    /// [`Config::validate_holds`] is: a name a newer set dropped must not stop the service.
    pub fn validate_icons(&self) -> Result<()> {
        let profiles = self.profiles.iter().flat_map(|p| {
            let dials = p.control_sets().filter_map(|c| c.dial).flat_map(|d| [Some(&d.face), d.active.as_ref()]);
            let keys = p.control_sets().flat_map(|c| c.keys()).flat_map(|k| [Some(&k.face), k.active.as_ref()]);
            keys.chain(dials).flatten().map(move |f| (p.name.as_str(), f))
        });
        let pinned = self.pinned.iter().flat_map(|p| [Some(&p.key.face), p.key.active.as_ref()]).flatten().map(|f| ("pinned key", f));
        for (place, face) in profiles.chain(pinned) {
            if let Some(name) = face.icon.as_deref()
                && !crate::icons::exists(name)
            {
                bail!("{place}: no icon called {name:?} (Lucide names, e.g. \"mic\", \"volume-2\")");
            }
        }
        Ok(())
    }

    /// The hold of every `keys` action and setup shortcut is within [`MAX_HOLD_MS`]. Kept apart
    /// from [`Config::validate`] so the service can still start on a file that breaks it (the
    /// binding is then skipped); everything that saves a config runs both.
    pub fn validate_holds(&self) -> Result<()> {
        for p in &self.profiles {
            for action in p.actions() {
                if let Action::Keys(k) = action {
                    split_hold(&k.combo()).with_context(|| format!("{}: keys action", p.name))?;
                }
            }
        }
        for p in &self.pinned {
            for action in [&p.key.press, &p.key.release, &p.key.long_press].into_iter().flatten() {
                if let Action::Keys(k) = action {
                    split_hold(&k.combo()).with_context(|| format!("pinned key {}: keys action", p.key.index))?;
                }
            }
        }
        for s in &self.setups {
            for shortcut in s.shortcuts() {
                split_hold(shortcut).with_context(|| format!("setup {:?}: shortcut {shortcut:?}", s.name))?;
            }
        }
        Ok(())
    }

    /// Setups and profile bases: names unique, references exist, no cycles.
    fn validate_setups(&self) -> Result<()> {
        let profile = |name: &str| self.profiles.iter().any(|p| p.name == name);
        let mut names = std::collections::HashSet::new();
        for s in &self.setups {
            if s.name.trim().is_empty() {
                bail!("a setup has no name");
            }
            if !names.insert(s.name.as_str()) {
                bail!("setup {:?} defined twice", s.name);
            }
            let mut listed = std::collections::HashSet::new();
            for p in &s.profiles {
                if !profile(p) {
                    bail!("setup {:?}: profile {p:?} does not exist", s.name);
                }
                if !listed.insert(p.as_str()) {
                    bail!("setup {:?}: profile {p:?} listed twice", s.name);
                }
            }
            if let Some(f) = &s.fallback {
                if !profile(f) {
                    bail!("setup {:?}: fallback {f:?} does not exist", s.name);
                }
                if listed.contains(f.as_str()) {
                    bail!("setup {:?}: fallback {f:?} is also in its profiles", s.name);
                }
            }
            if s.release_after == Some(0) {
                bail!("setup {:?}: release_after must be at least 1 minute", s.name);
            }
        }
        for p in &self.profiles {
            let mut seen = vec![p.name.as_str()];
            let mut next = p.base.as_deref();
            while let Some(b) = next {
                let Some(base) = self.profiles.iter().find(|x| x.name == b) else {
                    bail!("{}: base profile {b:?} does not exist", p.name);
                };
                if seen.contains(&b) {
                    bail!("{}: base profiles form a cycle ({} → {b})", p.name, seen.join(" → "));
                }
                seen.push(b);
                next = base.base.as_deref();
            }
        }
        Ok(())
    }

    /// The setups, or for a config without `[[setup]]` the implicit one that behaves exactly
    /// like [`Config::profile_for_app`]: [`IMPLICIT_SETUP`], follow, every profile but the
    /// first, the first as fallback.
    pub fn effective_setups(&self) -> Vec<Setup> {
        if !self.setups.is_empty() {
            return self.setups.clone();
        }
        let names: Vec<String> = self.profiles.iter().map(|p| p.name.clone()).collect();
        vec![Setup {
            name: IMPLICIT_SETUP.to_owned(),
            mode: Some(SetupMode::Follow),
            profiles: names.iter().skip(1).cloned().collect(),
            fallback: names.first().cloned(),
            ..Default::default()
        }]
    }

    /// The profile to use for a focused window class: the first non-default profile whose
    /// `apps` match, otherwise the default (first) profile.
    pub fn profile_for_app(&self, class: &str) -> usize {
        self.profiles
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, p)| p.apps.iter().any(|pat| glob_match(pat, class)))
            .map(|(i, _)| i)
            .unwrap_or(0)
    }
}

impl Config {
    /// Whether anything talks to OBS: an `[obs]` section, an `obs` action or an `obs` widget.
    /// Every `when` condition: of keys, pinned keys, dials and LED rules.
    pub fn conditions(&self) -> impl Iterator<Item = &Condition> {
        let sets = || self.profiles.iter().flat_map(Profile::control_sets);
        let keys = sets().flat_map(|c| c.keys()).chain(self.pinned.iter().map(|p| &p.key));
        let dials = sets().filter_map(|c| c.dial).filter_map(|d| d.when.as_ref());
        let leds = self.led_sets().flat_map(|l| l.rules.iter().flatten()).map(|r| &r.when);
        keys.filter_map(|k| k.when.as_ref()).chain(dials).chain(leds)
    }

    /// Every LED section: global, of profiles and of their modules.
    fn led_sets(&self) -> impl Iterator<Item = &Leds> {
        let profiles = self.profiles.iter().flat_map(|p| p.leds.iter().chain(p.modules.iter().filter_map(|m| m.leds.as_ref())));
        std::iter::once(&self.leds).chain(profiles)
    }

    pub fn uses_obs(&self) -> bool {
        let pinned = self.pinned.iter().map(|p| &p.key);
        let faces = self.profiles.iter().flat_map(Profile::control_sets).flat_map(|c| c.faces()).chain(pinned.clone().map(|k| &k.face));
        let actions = self.profiles.iter().flat_map(Profile::actions).chain(pinned.flat_map(|k| [&k.press, &k.release, &k.long_press]).flatten());
        !self.obs.is_empty()
            || self.conditions().any(|c| matches!(c, Condition::Obs { .. }))
            || actions.into_iter().any(|a| matches!(a, Action::Obs(_)))
            || faces.into_iter().any(|f| matches!(f.widget.as_ref().map(|w| &w.widget), Some(Widget::Obs { .. })))
    }
}

impl Config {
    /// Whether anything talks to Home Assistant: a `[homeassistant]` section, a
    /// `homeassistant` action, widget or condition.
    pub fn uses_homeassistant(&self) -> bool {
        !self.homeassistant.is_empty() || !self.ha_entities().is_empty() || self.all_actions().any(|a| matches!(a, Action::HomeAssistant(_)))
    }

    /// Whether anything talks to hox-commander: a `[hoxc]` section, a `hoxc` action or widget.
    pub fn uses_hoxc(&self) -> bool {
        let pinned = self.pinned.iter().map(|p| &p.key.face);
        let mut faces = self.profiles.iter().flat_map(Profile::control_sets).flat_map(|c| c.faces()).chain(pinned);
        !self.hoxc.is_empty()
            || faces.any(|f| f.widget.as_ref().is_some_and(|w| w.widget.is_hoxc()))
            || self.all_actions().any(|a| matches!(a, Action::Hoxc(_)))
    }

    /// The entities that `homeassistant` widgets and conditions show, sorted, without repeats.
    pub fn ha_entities(&self) -> Vec<String> {
        let pinned = self.pinned.iter().map(|p| &p.key);
        let faces = self.profiles.iter().flat_map(Profile::control_sets).flat_map(|c| c.faces()).chain(pinned.map(|k| &k.face));
        let widgets = faces.filter_map(|f| match f.widget.as_ref().map(|w| &w.widget) {
            Some(Widget::HomeAssistant { entity }) => Some(entity),
            _ => None,
        });
        let conditions = self.conditions().filter_map(|c| match c {
            Condition::HomeAssistant { entity, .. } => Some(entity),
            _ => None,
        });
        let mut all: Vec<String> = widgets.chain(conditions).filter(|e| !e.trim().is_empty()).cloned().collect();
        all.sort();
        all.dedup();
        all
    }

    /// Every action: of profiles and pinned keys.
    fn all_actions(&self) -> impl Iterator<Item = &Action> {
        let pinned = self.pinned.iter().flat_map(|p| [&p.key.press, &p.key.release]).flatten();
        self.profiles.iter().flat_map(Profile::actions).chain(pinned)
    }
}

impl Profile {
    /// Every action configured in this profile, its module sections included.
    pub fn actions(&self) -> impl Iterator<Item = &Action> {
        self.control_sets().flat_map(|c| c.actions())
    }

    /// The profile's own controls, then each module section's.
    pub fn control_sets(&self) -> impl Iterator<Item = Controls<'_>> {
        let own = Controls { pages: &self.pages, folders: &self.folders, dial: self.dial.as_ref(), faders: &self.faders, knobs: &self.knobs, rollers: &self.rollers };
        std::iter::once(own).chain(self.modules.iter().map(ModuleConfig::controls))
    }
}

/// `"next"`, `"prev"` or `"pick"` in a `profile` or `setup` action.
fn is_step(name: &str) -> bool {
    matches!(name, "next" | "prev" | "pick")
}

/// Case-insensitive match with `*` wildcards.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.to_lowercase(), text.to_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == t;
    }
    let mut rest = t.as_str();
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(part) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(pos) = rest.find(part) else { return false };
            rest = &rest[pos + part.len()..];
        }
    }
    true
}

/// Expand `~/` and make relative paths relative to `base`.
fn expand(base: &Path, p: &Path) -> PathBuf {
    if let Ok(rest) = p.strip_prefix("~")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if p.is_relative() { base.join(p) } else { p.to_owned() }
}

/// `%APPDATA%\openmasterhub\config.toml` on Windows.
#[cfg(windows)]
pub fn default_path() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("openmasterhub").join("config.toml")
}

/// `~/Library/Application Support/openmasterhub/config.toml` on macOS.
#[cfg(target_os = "macos")]
pub fn default_path() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support"))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("openmasterhub/config.toml")
}

/// `$XDG_CONFIG_HOME/openmasterhub/config.toml`
#[cfg(not(any(windows, target_os = "macos")))]
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("openmasterhub/config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses_and_roundtrips() {
        let text = include_str!("../../../examples/config.toml");
        let cfg = Config::parse(text, Path::new("/x")).unwrap();
        assert!(cfg.profiles.len() >= 2);
        assert!(!cfg.profiles[0].pages.is_empty());
        let again = Config::parse(&cfg.to_toml().unwrap(), Path::new("/x")).unwrap();
        assert_eq!(cfg, again);
        let claude = cfg.profiles.iter().find(|p| p.name == "Claude").unwrap();
        let pin = &cfg.pinned[0];
        assert_eq!(pin.key.press, Some(Action::Profile("Claude".into())));
        let main = &cfg.profiles[0].pages[0];
        assert_eq!(cfg.key("Default", main, pin.key.index), Some(&pin.key));
        assert_ne!(cfg.key("Claude", &claude.pages[0], pin.key.index), Some(&pin.key));
        let key = claude.pages[0].key(2).unwrap();
        assert_eq!(key.face.widget, Some(Widget::ClaudeSession { slot: 2 }.into()));
        assert_eq!(key.press, Some(Action::Session(2)));
        let left = claude.rollers.iter().find(|r| r.side == Side::Left).unwrap();
        assert_eq!(left.toward, Some(Action::Sessions("next".into())));
    }

    #[test]
    fn colors_actions_widgets() {
        assert_eq!(Color::parse("#ff8000"), Some(Color(Rgb::new(255, 128, 0))));
        assert_eq!(Color::parse("ff8000"), None);
        let cfg = Config::parse(
            r##"
            [[profile]]
            name = "Default"
            [[profile.page]]
            name = "Main"
            [[profile.page.key]]
            index = 3
            label = "Mute"
            background = "#c81e1e"
            widget = { kind = "clock", format = "%H:%M:%S" }
            press = { keys = "ctrl+shift+m" }
            [[profile.page.key]]
            index = 4
            press = { page = "next" }
            "##,
            Path::new("/"),
        )
        .unwrap();
        let key = &cfg.profiles[0].pages[0].keys[0];
        assert_eq!(key.press, Some(Action::Keys("ctrl+shift+m".into())));
        assert_eq!(key.face.widget, Some(Widget::Clock { format: Some("%H:%M:%S".into()) }.into()));
    }

    #[test]
    fn rejects_dangling_references() {
        let bad_folder = "[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=0\npress={folder='Nope'}\n";
        assert!(Config::parse(bad_folder, Path::new("/")).is_err());
        let bad_index = "[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=15\n";
        assert!(Config::parse(bad_index, Path::new("/")).is_err());
        let bad_volume = "[[profile]]\nname='A'\n[profile.dial]\ncw={volume='up'}\n";
        assert!(Config::parse(bad_volume, Path::new("/")).is_err());
        let sessions = |dir: &str| format!("[[profile]]\nname='A'\n[[profile.roller]]\nside='left'\naway={{sessions='{dir}'}}\n");
        assert!(Config::parse(&sessions("prev"), Path::new("/")).is_ok());
        assert!(Config::parse(&sessions("up"), Path::new("/")).is_err());
        let sort = |s: &str| Config::parse(&format!("[status]\nsort='{s}'\n"), Path::new("/")).map(|c| c.status.sort);
        assert_eq!(sort("urgent").unwrap(), SessionSort::Urgent);
        assert_eq!(sort("changed").unwrap(), SessionSort::Changed);
        assert_eq!(sort("started").unwrap(), SessionSort::Started);
        assert_eq!(Config::parse("", Path::new("/")).unwrap().status.sort, SessionSort::Urgent);
        assert!(sort("newest").is_err());
        let pin = |extra: &str| format!("[[pinned]]\nindex=4\n{extra}\n[[profile]]\nname='A'\n");
        assert!(Config::parse(&pin("press={profile='A'}\nexcept=['A']"), Path::new("/")).is_ok());
        assert!(Config::parse(&pin("except=['Nope']"), Path::new("/")).is_err());
        assert!(Config::parse(&pin("press={folder='F'}"), Path::new("/")).is_err());
        assert!(Config::parse(&pin("press={profile='Nope'}"), Path::new("/")).is_err());
        assert!(Config::parse(&pin("labl='typo'"), Path::new("/")).is_err());
    }

    #[test]
    fn starter_config_parses() {
        let cfg = Config::parse(include_str!("../../../examples/starter.toml"), Path::new("/x")).unwrap();
        assert_eq!(cfg.profiles[0].dial.as_ref().unwrap().press, Some(Action::Mute(Mute::Toggle.into())));
    }

    #[test]
    fn volume_changes() {
        assert_eq!(VolumeChange::parse("+2", None), Some(VolumeChange::By(2)));
        assert_eq!(VolumeChange::parse("-5", None), Some(VolumeChange::By(-5)));
        assert_eq!(VolumeChange::parse("40", None), Some(VolumeChange::To(40)));
        assert_eq!(VolumeChange::parse("{value}", Some(73)), Some(VolumeChange::To(73)));
        assert_eq!(VolumeChange::parse("101", None), None);
        assert_eq!(VolumeChange::parse("up", None), None);
        assert_eq!(VolumeChange::By(5).apply(0.98), 1.0);
        assert_eq!(VolumeChange::By(-10).apply(0.05), 0.0);
        assert_eq!(VolumeChange::To(50).apply(0.9), 0.5);
    }

    #[test]
    fn orientation_per_base() {
        let text = r#"
            orientation = "landscape"
            [[base]]
            serial = "BASE2"
            orientation = "portrait"
            [[base]]
            serial = "BASE3"
        "#;
        let cfg = Config::parse(text, Path::new(".")).unwrap();
        assert_eq!(cfg.orientation_of("BASE1"), Orientation::Landscape);
        assert_eq!(cfg.orientation_of("BASE2"), Orientation::Portrait);
        assert_eq!(cfg.orientation_of("BASE3"), Orientation::Landscape, "no own orientation: the global one");
        assert!(toml::to_string(&cfg).unwrap().contains("[[base]]"));
    }

    #[test]
    fn app_matching() {
        assert!(glob_match("obs", "OBS"));
        assert!(glob_match("steam_app_*", "steam_app_1234"));
        assert!(glob_match("*firefox*", "org.mozilla.firefox"));
        assert!(!glob_match("obs", "obsidian"));
        let cfg = Config {
            profiles: vec![
                Profile { name: "Default".into(), ..Default::default() },
                Profile { name: "Stream".into(), apps: vec!["obs".into()], ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(cfg.profile_for_app("obs"), 1);
        assert_eq!(cfg.profile_for_app("kitty"), 0);
    }

    #[test]
    fn audio_targets() {
        let text = r#"
            [[audio_group]]
            name = "Games"
            apps = ["cs2"]
            steam = true

            [[profile]]
            name = "Default"
            [[profile.fader]]
            index = 0
            change = { volume = "{value}" }
            [[profile.fader]]
            index = 1
            change = { volume = { level = "{value}", app = "discord" } }
            [[profile.fader]]
            index = 2
            change = { volume = { level = "{value}", group = "Games" } }
            [[profile.fader]]
            index = 3
            change = { volume = { level = "{value}", input = "default" } }
            [[profile.fader]]
            index = 4
            change = { volume = { level = "{value}", output = "*headphones*" } }
            [[profile.knob]]
            index = 0
            press = { mute = { state = "toggle", input = "Blue Yeti" } }
        "#;
        let cfg = Config::parse(text, Path::new("/x")).unwrap();
        let p = &cfg.profiles[0];
        let target = |i: usize| match &p.faders[i].change {
            Some(Action::Volume(v)) => v.target.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(target(0), AudioTarget::Output);
        assert_eq!(target(1), AudioTarget::App("discord".into()));
        assert_eq!(target(2), AudioTarget::Group("Games".into()));
        assert_eq!(target(3), AudioTarget::Input);
        assert_eq!(target(4), AudioTarget::OutputDevice("*headphones*".into()));
        assert_eq!(
            p.knobs[0].press,
            Some(Action::Mute(MuteAction { state: Mute::Toggle, target: AudioTarget::InputDevice("Blue Yeti".into()) }))
        );
        assert!(cfg.audio_groups[0].steam);

        let toml = cfg.to_toml().unwrap();
        assert!(toml.contains(r#"volume = "{value}""#), "{toml}");
        assert!(toml.contains(r#"state = "toggle""#), "{toml}");
        assert_eq!(Config::parse(&toml, Path::new("/x")).unwrap(), cfg);

        let json = serde_json::to_string(&p.faders[1].change).unwrap();
        assert_eq!(json, r#"{"volume":{"level":"{value}","app":"discord"}}"#);

        let bad = |change: &str| Config::parse(&format!("[[profile]]\nname = \"a\"\n[[profile.fader]]\nindex = 0\nchange = {change}\n"), Path::new("/x"));
        assert!(bad(r#"{ volume = { level = "1", app = "a", group = "b" } }"#).is_err());
        assert!(bad(r#"{ volume = { level = "1", group = "nope" } }"#).is_err());
        assert!(bad(r#"{ volume = { level = "loud", app = "a" } }"#).is_err());
        assert!(bad(r#"{ volume = { level = "1", device = "a" } }"#).is_err());
    }

    #[test]
    fn media_actions() {
        let text = r#"
            [[profile]]
            name = "Default"
            [[profile.knob]]
            index = 0
            press = { media = "playpause" }
            cw = { media = { command = "next", player = "spotify" } }
            ccw = { media = { command = "prev" } }
        "#;
        let cfg = Config::parse(text, Path::new("/x")).unwrap();
        let k = &cfg.profiles[0].knobs[0];
        assert_eq!(k.press, Some(Action::Media(MediaCommand::Playpause.into())));
        assert_eq!(k.cw, Some(Action::Media(MediaAction { command: MediaCommand::Next, player: Some("spotify".into()) })));
        assert_eq!(k.ccw, Some(Action::Media(MediaCommand::Prev.into())));

        // Without a player the table form is written back as the short form.
        let toml = cfg.to_toml().unwrap();
        assert!(toml.contains("[profile.knob.ccw]\nmedia = \"prev\"\n"), "{toml}");
        assert_eq!(Config::parse(&toml, Path::new("/x")).unwrap(), cfg);
        assert_eq!(serde_json::to_string(&k.cw).unwrap(), r#"{"media":{"command":"next","player":"spotify"}}"#);

        let bad = |press: &str| Config::parse(&format!("[[profile]]\nname = \"a\"\n[[profile.knob]]\nindex = 0\npress = {press}\n"), Path::new("/x"));
        assert!(bad(r#"{ media = "rewind" }"#).is_err());
        assert!(bad(r#"{ media = { command = "next", player = " " } }"#).is_err());
        assert!(bad(r#"{ media = { command = "next", app = "spotify" } }"#).is_err());
        assert!(bad(r#"{ media = { command = "next", player = "org.mpris.MediaPlayer2." } }"#).is_err());

        // Spaces and the MPRIS prefix are dropped, so the name matches as written.
        let player = |p: &str| match Config::parse(&format!("[[profile]]\nname = \"a\"\n[[profile.knob]]\nindex = 0\npress = {{ media = {{ command = \"next\", player = \"{p}\" }} }}\n"), Path::new("/x")).unwrap().profiles[0].knobs[0].press.clone() {
            Some(Action::Media(m)) => m.player,
            other => panic!("{other:?}"),
        };
        assert_eq!(player(" spotify "), Some("spotify".into()));
        assert_eq!(player("org.mpris.MediaPlayer2.firefox.instance_1_84"), Some("firefox.instance_1_84".into()));

        // A fader would run it on every step of a drag.
        let fader = Config::parse("[[profile]]\nname = \"a\"\n[[profile.fader]]\nindex = 0\nchange = { media = \"next\" }\n", Path::new("/x"));
        assert!(fader.unwrap_err().to_string().contains("drag"));
    }

    #[test]
    fn brightness_per_module() {
        let text = "[leds]\nbrightness = { base = 80, knob = 0 }\n[[profile]]\nname = \"a\"\n[profile.leds]\nbrightness = { knob = 40 }\n[[profile]]\nname = \"b\"\n[profile.leds]\nbrightness = 30\n";
        let cfg = Config::parse(text, Path::new("/x")).unwrap();
        let b = cfg.leds.brightness.clone().unwrap();
        assert_eq!([b.level("base", 0), b.level("knob", 2), b.level("fader", 0)], [Some(80), Some(0), None]);
        let a = cfg.leds_of("a").brightness.unwrap();
        assert_eq!([a.level("base", 0), a.level("knob", 1), a.level("fader", 0)], [Some(80), Some(40), None]);
        assert_eq!(cfg.leds_of("b").brightness, Some(Brightness::All(30)));
        assert_eq!(Config::parse(&cfg.to_toml().unwrap(), Path::new("/x")).unwrap(), cfg);
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""brightness":{"base":80,"knob":0}"#), "{json}");
        assert_eq!(serde_json::from_str::<Config>(&json).unwrap(), cfg);

        let bad = |leds: &str| Config::parse(&format!("[leds]\n{leds}\n"), Path::new("/x"));
        assert!(bad("brightness = 101").is_err());
        assert!(bad("brightness = { fader = 120 }").is_err());
        assert!(bad("brightness = { roller = 10 }").is_err());
        assert!(bad("brightness = 0").is_ok());
        assert!(bad("brightness = { knob = [100, 0, 40], fader = [1, 2, 3, 4, 5] }").is_ok());
        assert!(bad("brightness = { knob = [1, 2, 3, 4] }").is_err());
        assert!(bad("brightness = { fader = [10, 101] }").is_err());
    }

    #[test]
    fn brightness_per_led() {
        let cfg = Config::parse("[leds]\nbrightness = { knob = [100, 0, 40], fader = 50 }\n", Path::new("/x")).unwrap();
        let b = cfg.leds.brightness.clone().unwrap();
        assert_eq!((0..3).map(|i| b.level("knob", i)).collect::<Vec<_>>(), [Some(100), Some(0), Some(40)]);
        assert_eq!(b.level("fader", 4), Some(50));
        assert_eq!(b.level("base", 0), None);
        assert_eq!(Config::parse(&cfg.to_toml().unwrap(), Path::new("/x")).unwrap(), cfg);
        // A profile's per-module list replaces that module only.
        let over = b.overlay(&Brightness::Modules(ModuleBrightness { fader: Some(OneOrMany::Many(vec![0, 0])), ..Default::default() }));
        assert_eq!([over.level("knob", 1), over.level("fader", 1), over.level("fader", 2)], [Some(0), Some(0), None]);
    }

    #[test]
    fn idle_minutes_is_opt_in() {
        let parse = |t: &str| Config::parse(t, Path::new("/x"));
        assert!(!parse("").unwrap().to_toml().unwrap().contains("idle_minutes"));
        for n in [0, 1, 60, 65535] {
            let config = parse(&format!("idle_minutes = {n}")).unwrap();
            assert_eq!(parse(&config.to_toml().unwrap()).unwrap().idle_minutes, Some(n));
        }
        for invalid in ["-1", "65536", "1.5", "true"] {
            assert!(parse(&format!("idle_minutes = {invalid}")).is_err());
        }
    }

    #[test]
    fn hyprland_dpms_is_opt_in() {
        let parse = |t: &str| Config::parse(t, Path::new("/x"));
        let default = parse("").unwrap();
        assert!(!default.hyprland_dpms);
        assert!(!default.to_toml().unwrap().contains("hyprland_dpms"));
        let enabled = parse("hyprland_dpms = true").unwrap();
        assert!(enabled.hyprland_dpms);
        assert_eq!(parse(&enabled.to_toml().unwrap()).unwrap(), enabled);
        assert!(parse("hyprland_dpms = 1").is_err());
    }

    #[test]
    fn backlight_per_screen() {
        let parse = |t: &str| Config::parse(t, Path::new("/x"));
        let cfg = parse("backlight = { keypad = 70, dial = 20 }\n").unwrap();
        assert_eq!((cfg.backlight.of("keypad"), cfg.backlight.of("dial")), (70, 20));
        assert_eq!(parse(&cfg.to_toml().unwrap()).unwrap(), cfg);
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""backlight":{"keypad":70,"dial":20}"#), "{json}");
        let half = parse("backlight = { dial = 10 }\n").unwrap();
        assert_eq!((half.backlight.of("keypad"), half.backlight.of("dial")), (80, 10));
        let plain = parse("backlight = 55\n").unwrap();
        assert_eq!((plain.backlight.of("keypad"), plain.backlight.of("dial")), (55, 55));
        assert!(plain.to_toml().unwrap().contains("backlight = 55"));
        assert_eq!(parse("").unwrap().backlight, Backlight::All(80));
        assert!(parse("backlight = 101\n").is_err());
        assert!(parse("backlight = { dial = 300 }\n").is_err());
        assert!(parse("backlight = { base = 3 }\n").is_err());
    }

    /// No `[[setup]]`, `[app]` or other new key appears when a config does not set them.
    #[test]
    fn existing_configs_serialise_unchanged() {
        for text in [include_str!("../../../examples/config.toml"), include_str!("../../../examples/starter.toml")] {
            let cfg = Config::parse(text, Path::new("/x")).unwrap();
            let toml = cfg.to_toml().unwrap();
            for key in ["[app", "[[setup]]", "about =", "except_setups", "blink_on_setup", "knob_volume", "knob_mute_red", "knob_mute_color", "long_press", "fit =", "label_over_image", "refresh ="] {
                assert!(!toml.contains(key), "{key} in\n{toml}");
            }
            assert_eq!(Config::parse(&toml, Path::new("/x")).unwrap(), cfg);
            // The app sends configs back as JSON.
            let json = serde_json::to_string(&cfg).unwrap();
            assert_eq!(serde_json::from_str::<Config>(&json).unwrap(), cfg);
            assert!(!json.contains("\"app\"") && !json.contains("\"setup\""), "{json}");
        }
    }

    const SETUPS: &str = r##"
        [app]
        theme = "system"
        theme_dark = "orchid"
        density = "compact"
        first_run_done = true
        overlay = "all"
        future_setting = [1, 2]
        [app.feedback]
        toast = true
        in_fullscreen = false

        [status]
        blink_on_setup = false

        [leds]
        knob_volume = true
        knob_mute_red = true

        [[setup]]
        name = "Work"
        mode = "follow"
        profiles = ["Blender", "Claude"]
        fallback = "Desktop"
        color = "#5e63eb"
        shortcut = "ctrl+alt+1"
        show_on_dial = true

        [[setup]]
        name = "Stream"
        mode = "manual"
        profiles = ["Live", "Desktop"]
        wrap = true
        next = "ctrl+alt+f12"

        [[setup]]
        name = "Play"
        mode = "hybrid"
        profiles = ["Blender"]
        fallback = "Desktop"
        pin = "ctrl+alt+p"
        release = "timeout"
        release_after = 10

        [[pinned]]
        index = 8
        except = ["Claude"]
        except_setups = ["Stream"]
        press = { setup = "next" }

        [[profile]]
        name = "Desktop"
        color = "#c26a2b"
        about = "Everything else"
        [[profile.page]]
        name = "Main"
        [[profile.page.key]]
        index = 0
        press = { keys = { combo = "ctrl+shift+t", hold = 250 } }
        [[profile.page.key]]
        index = 1
        press = { profile = "next" }
        [[profile.page.key]]
        index = 2
        press = { pin = "toggle" }
        fit = "fill"
        label_over_image = true
        widget = { kind = "cpu_usage", refresh = 2 }
        [[profile.page.key]]
        index = 3
        press = { setup = "Play" }
        widget = { kind = "clock", format = "%H", refresh = 1 }
        [profile.dial]
        long_press = { profile = "pick" }

        [[profile]]
        name = "Blender"
        apps = ["blender"]
        base = "Desktop"

        [[profile]]
        name = "Claude"
        apps = ["*claude*"]

        [[profile]]
        name = "Live"
        base = "Blender"
    "##;

    #[test]
    fn setups_and_new_shapes_roundtrip() {
        let cfg = Config::parse(SETUPS, Path::new("/x")).unwrap();
        assert_eq!(cfg.setups.len(), 3);
        assert_eq!(cfg.setups[1].mode(), SetupMode::Manual);
        assert_eq!(cfg.setups[2].release, Some(ReleasePolicy::Timeout));
        assert_eq!(cfg.effective_setups(), cfg.setups);
        assert_eq!(cfg.app.theme.as_deref(), Some("system"));
        assert!(cfg.app.other.contains_key("future_setting"));
        assert!(!cfg.status.blink_on_setup);
        assert_eq!(cfg.pinned[0].except_setups, ["Stream"]);
        let keys = &cfg.profiles[0].pages[0].keys;
        let hold = KeysAction::Hold(KeysHold { combo: "ctrl+shift+t".into(), hold: Some(250) });
        assert_eq!(keys[0].press, Some(Action::Keys(hold.clone())));
        assert_eq!(hold.combo(), "ctrl+shift+t@250");
        assert_eq!(keys[2].press, Some(Action::Pin(PinAction::Toggle)));
        assert_eq!(keys[2].face.fit, Some(ImageFit::Fill));
        let w = keys[2].face.widget.as_ref().unwrap();
        assert_eq!((&w.widget, w.refresh), (&Widget::CpuUsage, Some(2)));
        assert_eq!(cfg.profiles[0].dial.as_ref().unwrap().long_press, Some(Action::Profile("pick".into())));
        assert_eq!(cfg.profiles[1].base.as_deref(), Some("Desktop"));

        let toml = cfg.to_toml().unwrap();
        assert_eq!(Config::parse(&toml, Path::new("/x")).unwrap(), cfg, "{toml}");
        for key in ["[[setup]]", "[app]", "future_setting", "[app.feedback]", "overlay = \"all\"", "blink_on_setup = false", "except_setups", "hold = 250"] {
            assert!(toml.contains(key), "{key} missing in\n{toml}");
        }
        // Unset setup fields stay unset.
        assert!(!toml.contains("show_on_dial = false") && !toml.contains("mode = \"follow\"\nprofiles = [\"Blender\"]"));

        // The app's JSON shapes (app/src/lib/types.ts).
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["setup"][0]["name"], "Work");
        assert_eq!(json["profile"][0]["page"][0]["key"][0]["press"], serde_json::json!({"keys": {"combo": "ctrl+shift+t", "hold": 250}}));
        assert_eq!(json["profile"][0]["page"][0]["key"][2]["widget"], serde_json::json!({"kind": "cpu_usage", "refresh": 2}));
        assert_eq!(json["profile"][0]["page"][0]["key"][2]["press"], serde_json::json!({"pin": "toggle"}));
        assert_eq!(json["app"]["feedback"]["toast"], true);
        assert_eq!(json["app"]["overlay"], "all");
        assert_eq!(serde_json::from_value::<Config>(json).unwrap(), cfg);
    }

    #[test]
    fn rejects_bad_setups() {
        let with = |find: &str, replace: &str| {
            assert!(SETUPS.contains(find), "{find}");
            Config::parse(&SETUPS.replacen(find, replace, 1), Path::new("/x"))
        };
        assert!(with("name = \"Stream\"", "name = \"Work\"").is_err(), "duplicate setup");
        assert!(with("profiles = [\"Blender\", \"Claude\"]", "profiles = [\"Blender\", \"Nope\"]").is_err());
        assert!(with("profiles = [\"Blender\", \"Claude\"]", "profiles = [\"Blender\", \"Blender\"]").is_err());
        assert!(with("profiles = [\"Blender\", \"Claude\"]", "profiles = [\"Desktop\"]").is_err(), "fallback in list");
        assert!(with("fallback = \"Desktop\"", "fallback = \"Nope\"").is_err());
        assert!(with("release_after = 10", "release_after = 0").is_err());
        assert!(with("release = \"timeout\"", "release = \"later\"").is_err());
        assert!(with("mode = \"hybrid\"", "mode = \"auto\"").is_err());
        assert!(with("except_setups = [\"Stream\"]", "except_setups = [\"Nope\"]").is_err());
        assert!(with("base = \"Desktop\"", "base = \"Nope\"").is_err());
        assert!(with("base = \"Desktop\"", "base = \"Live\"").is_err(), "cycle");
        assert!(with("base = \"Desktop\"", "base = \"Blender\"").is_err(), "own base");
        assert!(with("press = { setup = \"Play\" }", "press = { setup = \"Nope\" }").is_err());
        assert!(with("press = { profile = \"next\" }", "press = { profile = \"later\" }").is_err());
        assert!(with("press = { pin = \"toggle\" }", "press = { pin = \"hold\" }").is_err());
        assert!(with("refresh = 2", "refresh = 0").is_err());
        assert!(with("hold = 250", "hold = 250, tap = 1").is_err());
        assert!(with("wrap = true", "wrapp = true").is_err(), "unknown setup key");
        assert!(with("toast = true", "toast = 1").is_err());
        // A manual setup keeps a fallback from when it followed apps (the app leaves it).
        assert!(with("profiles = [\"Live\", \"Desktop\"]", "profiles = [\"Live\"]\nfallback = \"Desktop\"").is_ok());
    }

    /// Without `[[setup]]` the implicit setup picks exactly what `profile_for_app` picks.
    #[test]
    fn icons() {
        let toml = |face: &str, active: &str| format!("[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=0\n{face}\nwhen={{command='true'}}\nactive={{{active}}}\n");
        let cfg = Config::parse(&toml("icon='mic'\nimage='a.png'", "icon='mic-off'"), Path::new(".")).unwrap();
        assert!(cfg.validate_icons().is_ok());
        let key = &cfg.profiles[0].pages[0].keys[0];
        // The second look's icon takes the place of the picture underneath.
        let on = key.face_now(|_| true);
        assert_eq!((on.icon.as_deref(), on.image), (Some("mic-off"), None));
        assert!(key.face_now(|_| false).image.is_some());
        for (face, active) in [("icon='nope'", "label='x'"), ("icon='mic'", "icon='nope'")] {
            let cfg = Config::parse(&toml(face, active), Path::new(".")).unwrap();
            assert!(cfg.validate_icons().is_err(), "{face} {active}");
        }
    }

    #[test]
    fn timers() {
        let toml = |duration: u32| {
            format!("[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=0\nwidget={{kind='timer', name='tea', duration={duration}}}\npress={{timer={{command='toggle', name='tea'}}}}\nlong_press={{timer='reset'}}\n")
        };
        let cfg = Config::parse(&toml(180), Path::new(".")).unwrap();
        let key = &cfg.profiles[0].pages[0].keys[0];
        assert_eq!(key.press, Some(Action::Timer(TimerAction { command: TimerCommand::Toggle, name: Some("tea".into()) })));
        assert_eq!(key.long_press, Some(Action::Timer(TimerCommand::Reset.into())));
        // Saved in the form it was written, and read back the same.
        let saved = cfg.to_toml().unwrap();
        assert!(saved.contains("timer = \"reset\""), "{saved}");
        assert_eq!(Config::parse(&saved, Path::new(".")).unwrap(), cfg);
        assert!(Config::parse(&toml(0), Path::new(".")).is_err());
        assert!(Config::parse(&toml(MAX_TIMER_SECS + 1), Path::new(".")).is_err());
    }

    #[test]
    fn long_press_on_keys() {
        let toml = |ms: &str, pinned: &str| {
            format!("{ms}\n[[profile]]\nname='A'\n[[profile.page]]\nname='Main'\n[[profile.page.key]]\nindex=0\nlong_press={{keys='a'}}\n{pinned}")
        };
        let cfg = Config::parse(&toml("long_press_ms = 900", ""), Path::new(".")).unwrap();
        assert_eq!(cfg.long_press_ms, Some(900));
        // A key with only a long press is set, and the action is counted like the others.
        assert!(cfg.profiles[0].pages[0].keys[0].is_set());
        assert_eq!(cfg.profiles[0].actions().count(), 1);
        assert!(Config::parse(&toml("long_press_ms = 50", ""), Path::new(".")).is_err());
        assert!(Config::parse(&toml("long_press_ms = 60000", ""), Path::new(".")).is_err());
        assert!(Config::parse(&toml("", "[[pinned]]\nindex=1\nlong_press={profile='Gone'}\n"), Path::new(".")).is_err());
    }

    #[test]
    fn holds_are_limited() {
        assert_eq!(split_hold("o").unwrap(), ("o", 0));
        assert_eq!(split_hold("o@700").unwrap(), ("o", 700));
        assert!(split_hold("o@3001").is_err());
        assert!(split_hold("o@x").is_err());
        let toml = |ms: u64| format!("[[profile]]\nname='A'\n[profile.dial]\npress={{keys={{combo='o', hold={ms}}}}}\n[[pinned]]\nindex=0\nrelease={{keys='p@{ms}'}}\n");
        let ok = Config::parse(&toml(MAX_HOLD_MS), Path::new(".")).unwrap();
        assert!(ok.validate_holds().is_ok());
        // `validate` leaves it to `validate_holds`, so the service can start on such a file.
        let over = Config::parse(&toml(MAX_HOLD_MS + 1), Path::new(".")).unwrap();
        assert!(over.validate_holds().is_err());
    }

    #[test]
    fn implicit_setup_matches_legacy() {
        let cfg = Config::parse(include_str!("../../../examples/config.toml"), Path::new("/x")).unwrap();
        let setups = cfg.effective_setups();
        assert_eq!(setups.len(), 1);
        let s = &setups[0];
        assert_eq!((s.name.as_str(), s.mode()), (IMPLICIT_SETUP, SetupMode::Follow));
        assert_eq!(s.fallback.as_ref(), Some(&cfg.profiles[0].name));
        let names: Vec<&String> = cfg.profiles.iter().skip(1).map(|p| &p.name).collect();
        assert_eq!(s.profiles.iter().collect::<Vec<_>>(), names);
        let pick = |class: &str| {
            s.profiles
                .iter()
                .find(|n| cfg.profiles.iter().any(|p| &p.name == *n && p.apps.iter().any(|a| glob_match(a, class))))
                .or(s.fallback.as_ref())
                .and_then(|n| cfg.profiles.iter().position(|p| &p.name == n))
                .unwrap()
        };
        let classes = cfg.profiles.iter().flat_map(|p| &p.apps).map(|a| a.replace('*', "x")).chain(["kitty".to_owned(), String::new()]);
        for class in classes {
            assert_eq!(pick(&class), cfg.profile_for_app(&class), "{class}");
        }
        assert_eq!(Config::default().effective_setups()[0].fallback, None);
        // An implicit setup's name works in setup actions and except_setups.
        assert!(Config::parse("[[pinned]]\nindex=0\npress={setup='Default'}\nexcept_setups=['Default']\n", Path::new("/")).is_ok());
    }

    #[test]
    fn homeassistant_actions_widgets_and_conditions() {
        let text = r##"
[homeassistant]
url = "http://ha.lan:8123"
token = "abc"

[[profile]]
name = "Home"
[[profile.page]]
name = "P"
[[profile.page.key]]
index = 0
widget = { kind = "homeassistant", entity = "light.desk" }
press = { homeassistant = { toggle = "light.desk" } }
[[profile.page.key]]
index = 1
press = { homeassistant = { turn_on = "scene.movie" } }
when = { homeassistant = { entity = "alarm_control_panel.home", state = "armed_away" } }
active = { background = "#ff0000" }
[[profile.page.key]]
index = 2
press = { homeassistant = { call = { service = "light.turn_on", entity = "light.desk", data = { rgb_color = [255, 0, 0], transition = 2 } } } }
[profile.dial]
cw = { homeassistant = { brightness = { entity = "light.desk", level = "+10" } } }
[[profile.fader]]
index = 0
change = { homeassistant = { volume = { entity = "media_player.tv", level = "{value}" } } }
[[profile.knob]]
index = 0
cw = { homeassistant = { position = { entity = "cover.office_blind", level = "+5" } } }
press = { homeassistant = { stop = "cover.office_blind" } }
"##;
        let cfg = Config::parse(text, Path::new(".")).unwrap();
        assert!(cfg.uses_homeassistant());
        assert_eq!(cfg.homeassistant.ws_url(), "ws://ha.lan:8123/api/websocket");
        assert_eq!(cfg.ha_entities(), vec!["alarm_control_panel.home".to_owned(), "light.desk".to_owned()]);
        let key = |i: u8| cfg.profiles[0].pages[0].key(i).unwrap();
        assert_eq!(key(0).press, Some(Action::HomeAssistant(HaAction::Toggle("light.desk".into()))));
        assert_eq!(key(0).face.widget.as_ref().unwrap().widget, Widget::HomeAssistant { entity: "light.desk".into() });
        assert_eq!(key(1).when, Some(Condition::HomeAssistant { entity: "alarm_control_panel.home".into(), state: Some("armed_away".into()) }));
        let knob = &cfg.profiles[0].knobs[0];
        assert_eq!(knob.cw, Some(Action::HomeAssistant(HaAction::Position(HaLevel { entity: "cover.office_blind".into(), level: "+5".into() }))));
        assert_eq!(knob.press, Some(Action::HomeAssistant(HaAction::Stop("cover.office_blind".into()))));
        let Some(Action::HomeAssistant(HaAction::Call(c))) = &key(2).press else { panic!() };
        assert_eq!(c.data.as_ref().unwrap()["rgb_color"], serde_json::json!([255, 0, 0]));
        // Round trip.
        let back = toml::to_string(&cfg).unwrap();
        assert_eq!(Config::parse(&back, Path::new(".")).unwrap(), cfg);
        // The same action as JSON (run_action, MCP).
        let a: Action = serde_json::from_value(serde_json::json!({ "homeassistant": { "turn_off": "switch.fan" } })).unwrap();
        assert_eq!(a, Action::HomeAssistant(HaAction::TurnOff("switch.fan".into())));

        for bad in ["toggle = \"desk\"", "brightness = { entity = \"light.desk\", level = \"bright\" }", "call = { service = \"turn_on\" }", "dim = \"light.desk\""] {
            let t = format!("[[profile]]\nname='A'\n[profile.dial]\npress = {{ homeassistant = {{ {bad} }} }}\n");
            assert!(Config::parse(&t, Path::new(".")).is_err(), "{bad}");
        }
        let plain = Config::parse("[[profile]]\nname='A'\n", Path::new(".")).unwrap();
        assert!(!plain.uses_homeassistant());
    }

    #[test]
    fn homeassistant_urls() {
        let url = |u: &str| HaSettings { url: Some(u.into()), token: None }.ws_url();
        assert_eq!(HaSettings::default().ws_url(), "ws://homeassistant.local:8123/api/websocket");
        assert_eq!(url("https://ha.example.com/"), "wss://ha.example.com/api/websocket");
        assert_eq!(url("192.168.1.5:8123"), "ws://192.168.1.5:8123/api/websocket");
        assert_eq!(url("ws://ha:8123/api/websocket"), "ws://ha:8123/api/websocket");
    }

    #[test]
    fn obs_actions_and_widgets() {
        let text = r#"
[obs]
password = "pw"

[[profile]]
name = "Stream"
[[profile.page]]
name = "P"
[[profile.page.key]]
index = 0
widget = { kind = "obs", show = "scene", name = "Live" }
press = { obs = { scene = "Live" } }
[[profile.page.key]]
index = 1
press = { obs = { mute = { input = "Mic/Aux" } } }
[[profile.page.key]]
index = 2
press = { obs = { record = "pause" } }
[profile.dial]
cw = { obs = { scenes = "next" } }
[[profile.fader]]
index = 0
change = { obs = { volume = { input = "Mic/Aux", level = "{value}" } } }
"#;
        let cfg = Config::parse(text, Path::new(".")).unwrap();
        assert!(cfg.uses_obs());
        assert_eq!(cfg.obs.url(), ObsSettings::DEFAULT_URL);
        let key = |i: u8| cfg.profiles[0].pages[0].key(i).unwrap();
        assert_eq!(key(0).press, Some(Action::Obs(ObsAction::Scene("Live".into()))));
        assert_eq!(key(1).press, Some(Action::Obs(ObsAction::Mute(ObsMute { input: "Mic/Aux".into(), state: Mute::Toggle }))));
        assert_eq!(key(0).face.widget.as_ref().unwrap().widget, Widget::Obs { show: ObsShow::Scene, name: Some("Live".into()) });
        // Round trip, with the default state left out.
        let back = toml::to_string(&cfg).unwrap();
        assert!(back.contains("mute = { input = \"Mic/Aux\" }") || back.contains("input = \"Mic/Aux\""), "{back}");
        assert_eq!(Config::parse(&back, Path::new(".")).unwrap(), cfg);

        for bad in ["scenes = \"up\"", "volume = { input = \"Mic\", level = \"loud\" }", "scene = \"\"", "record = \"go\""] {
            let t = format!("[[profile]]\nname='A'\n[profile.dial]\npress = {{ obs = {{ {bad} }} }}\n");
            assert!(Config::parse(&t, Path::new(".")).is_err(), "{bad}");
        }
        let plain = Config::parse("[[profile]]\nname='A'\n", Path::new(".")).unwrap();
        assert!(!plain.uses_obs());
    }


    #[test]
    fn conditional_faces_and_led_rules() {
        let text = r##"
[[audio_group]]
name = "Games"
apps = ["*"]

[[leds.rule]]
when = { muted = { input = "default" } }
led = [{ knob = 0 }, "base"]
color = "#ff0000"
effect = "breathing"

[[profile]]
name = "A"
[[profile.page]]
name = "P"
[[profile.page.key]]
index = 0
label = "Mic"
background = "#1a7f37"
press = { mute = { state = "toggle", input = "default" } }
when = { muted = { input = "default" } }
active = { label = "Muted", background = "#c62828" }
[[profile.page.key]]
index = 1
when = { obs = { show = "record" } }
active = { background = "#ff0000" }
[[profile.page.key]]
index = 2
when = { command = "pgrep -x obs" }
active = { text_color = "#00ff00" }
[profile.dial]
when = { muted = { group = "Games" } }
active = { label = "Games muted" }
"##;
        let cfg = Config::parse(text, Path::new(".")).unwrap();
        let key = |i: u8| cfg.profiles[0].pages[0].key(i).unwrap().clone();
        let mic = Condition::Muted(AudioTarget::Input);
        assert_eq!(key(0).when, Some(mic.clone()));
        assert_eq!(key(1).when, Some(Condition::Obs { show: ObsShow::Record, name: None }));
        assert_eq!(key(2).when, Some(Condition::Command("pgrep -x obs".into())));
        assert!(cfg.uses_obs());
        assert_eq!(cfg.conditions().count(), 5);

        // The active face replaces only what it sets.
        assert_eq!(key(0).face_now(|_| false).label.as_deref(), Some("Mic"));
        let on = key(0).face_now(|c| *c == mic);
        assert_eq!((on.label.as_deref(), on.background), (Some("Muted"), Color::parse("#c62828")));
        let on = key(2).face_now(|_| true);
        assert_eq!((on.label, on.text_color), (None, Color::parse("#00ff00")));

        let rule = &cfg.leds.rules.as_ref().unwrap()[0];
        assert_eq!(rule.zones(), vec![crate::ipc::LedZone::Knob(0), crate::ipc::LedZone::Base]);
        assert_eq!(rule.effect, Some(LedEffect::Breathing));

        // Round trip.
        assert_eq!(Config::parse(&cfg.to_toml().unwrap(), Path::new(".")).unwrap(), cfg);
        // The default output is `muted = {}`.
        let short = "[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=0\nwhen={muted={}}\nactive={label='x'}\n";
        let cfg = Config::parse(short, Path::new(".")).unwrap();
        assert_eq!(cfg.profiles[0].pages[0].keys[0].when, Some(Condition::Muted(AudioTarget::Output)));
    }

    #[test]
    fn bad_conditions_are_rejected() {
        let key = |extra: &str| format!("[[profile]]\nname='A'\n[[profile.page]]\nname='P'\n[[profile.page.key]]\nindex=0\n{extra}\n");
        let bad = [
            "when={}\nactive={label='x'}",
            "when={muted={}, command='true'}\nactive={label='x'}",
            "when={muted={group='Nope'}}\nactive={label='x'}",
            "active={label='x'}",
            "when={muted={input='default', app='x'}}",
        ];
        for b in bad {
            assert!(Config::parse(&key(b), Path::new(".")).is_err(), "{b}");
        }
        let rule = |r: &str| format!("[[leds.rule]]\n{r}\n[[profile]]\nname='A'\n");
        for b in ["when={muted={}}\nled={knob=3}", "when={muted={}}\nled={fader=5}", "when={muted={}}\nled='base'\nbrightness=101", "when={muted={}}\nled='base'\neffect='disco'"] {
            assert!(Config::parse(&rule(b), Path::new(".")).is_err(), "{b}");
        }
        assert!(Config::parse(&rule("when={muted={}}\nled='base'\ncolor='#ff0000'"), Path::new(".")).is_ok());
    }

    #[test]
    fn knob_lights_inherit_the_mute_colour_unless_overridden() {
        let mut c = Config::parse(r##"
[leds]
knob_mute_color = "#ff8080"
[[profile]]
name = "A"
[[profile.module]]
serial = "K1"
leds = { knob = "#ffffff" }
[[profile.module]]
serial = "K2"
leds = { knob_mute_color = "#ffaa00" }
"##, Path::new(".")).unwrap();
        assert_eq!(c.leds_for("A", "K1").knob_mute_color, Color::parse("#ff8080"));
        c.leds.knob_mute_color = Color::parse("#aa0000");
        assert_eq!(c.leds_for("A", "K1").knob_mute_color, c.leds.knob_mute_color);
        assert_eq!(c.leds_for("A", "K2").knob_mute_color, Color::parse("#ffaa00"));
    }

    #[test]
    fn modules_with_lights_of_their_own() {
        let text = r##"
[leds]
fader = "#0000ff"
brightness = 50
[[profile]]
name = "Base"
[[profile.module]]
serial = "F2"
leds = { fader = "#00ff00" }
[[profile]]
name = "A"
base = "Base"
[profile.leds]
knob = "#ffffff"
[[profile.module]]
serial = "F2"
leds = { brightness = { fader = [100, 0] } }
"##;
        let c = Config::parse(text, Path::new(".")).unwrap();
        let mine = c.leds_for("A", "F2");
        assert_eq!(mine.fader, Some(OneOrMany::One(Color::parse("#00ff00").unwrap())));
        assert_eq!(mine.knob, Some(OneOrMany::One(Color::parse("#ffffff").unwrap())));
        let b = mine.brightness.unwrap();
        assert_eq!((b.level("fader", 0), b.level("fader", 1), b.level("fader", 2)), (Some(100), Some(0), None));
        assert_eq!(b.level("knob", 0), Some(50));
        // Another fader module keeps the profile's lights.
        assert_eq!(c.leds_for("A", "F1"), c.leds_of("A"));
        // A section with lights only gives no controls.
        assert!(c.module_of("A", "F2", ModuleKind::Fader).is_none());
    }

    #[test]
    fn modules_with_controls_of_their_own() {
        let text = r#"
[[profile]]
name = "Base"
[[profile.module]]
serial = "D2"
dial = { cw = { keys = "a" } }

[[profile]]
name = "A"
base = "Base"
[[profile.page]]
name = "Main"
[[profile.module]]
serial = "K2"
name = "Left keypad"
[[profile.module.page]]
name = "Own"
[[profile.module.page.key]]
index = 0
press = { page = "Own" }
"#;
        let c = Config::parse(text, Path::new(".")).unwrap();
        assert_eq!(c.module_of("A", "K2", ModuleKind::Keypad).and_then(|m| m.name.as_deref()), Some("Left keypad"));
        // Only for the kind it sets, and inherited from a base.
        assert!(c.module_of("A", "K2", ModuleKind::Dial).is_none());
        assert!(c.module_of("A", "D2", ModuleKind::Dial).is_some());
        assert!(c.module_of("A", "K1", ModuleKind::Keypad).is_none());
        let bad = [
            // A page only the profile has.
            text.replace(r#"press = { page = "Own" }"#, r#"press = { page = "Main" }"#),
            text.replace(r#"name = "Left keypad""#, "name = \"Left keypad\"\nbogus = 1"),
            text.replace("[[profile.module.page]]", "[[profile.module]]\nserial = \"K2\"\n[[profile.module.page]]"),
        ];
        for b in bad {
            assert!(Config::parse(&b, Path::new(".")).is_err(), "{b}");
        }
    }
}
