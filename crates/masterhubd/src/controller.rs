//! The controller owns all hub state (profile, page, folder stack, what every display shows)
//! and is the only place that decides what happens on input. Workers do I/O, the IPC server
//! reads the shared [`Snapshot`].

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use masterhub_core::config::{
    Action, AudioTarget, KEY_COLS, LONG_PRESS_MS, Color, Condition, Config, DialConfig, Face, ImageFit, LedEffect, LedRule, Leds, ModuleConfig, OneOrMany,
    Page, PageView, PinAction, SessionSort, Setup, SetupMode, Side, Widget,
};
use masterhub_core::ipc::{
    ClaimState, Controls, DisplayImage, Event, GUI_APP_ID, HubState, InputMsg, LedZone, ModulePage, ModuleState, Reason, Status, TARGET_DIAL,
};
use masterhub_core::layout;
use masterhub_core::render::{self, DIAL_SIZE, KEY_SIZE, LiveData, Picture, Renderer, load_picture_area};
use masterhub_proto::{
    ImageTarget, InputReport, KEY_COUNT, KeyTracker, LedMode, LedTarget, ModuleKind, Rgb, Roll, Rotation,
    led_brightness, led_color, led_mode,
};

use crate::actions::Request;
use crate::claude::SessionFile;
use crate::claude::desktop::View;
use crate::ipc::Broadcaster;
use crate::hid::ModuleInfo;
use crate::setups::{self, Engine, Pin};
use crate::state::State;
use crate::stats::Stats;
use crate::surface::{Claim, Claims, Control, LedState};
use crate::worker::DeviceCmd;

mod power;
#[cfg(all(test, target_os = "linux"))]
mod reliability;
#[cfg(all(test, target_os = "linux"))]
mod simulator;
mod sources;
mod timers;

pub enum Msg {
    Source {
        owner: masterhub_sessions::Connection,
        method: masterhub_sessions::Method,
        events: std::sync::mpsc::SyncSender<masterhub_sessions::Activation>,
        reply: std::sync::mpsc::SyncSender<Result<masterhub_sessions::Accepted, &'static str>>,
    },
    SourceGone(masterhub_sessions::Connection),
    #[cfg(target_os = "linux")]
    DisplaySleep(Option<std::sync::mpsc::SyncSender<()>>),
    /// `needs_replug`: it ignored the switch to software mode (firmware quirk).
    Connected { info: ModuleInfo, firmware: Option<String>, commands: Sender<DeviceCmd>, needs_replug: bool },
    Disconnected { serial: String },
    Input { serial: String, report: InputReport, at: Instant },
    ActiveApp(String),
    /// The focused window's title; sent just before its `ActiveApp` (and when it changes).
    /// Only the Hyprland and Sway backends send it so far.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    ActiveTitle(String),
    /// A validated config from the app (IPC) (already saved to disk) with its TOML text.
    ApplyConfig { config: Box<Config>, text: String },
    SetProfile(String),
    ShowPage(String),
    /// Stop or resume the actions bound to controls (`run_action` and claims keep working).
    Pause(bool),
    SetSetup(String),
    /// Pin a profile (the live one when `None`) in the active hybrid setup.
    Pin(Option<String>),
    ReleasePin,
    /// Flash a module so the user can find it.
    Identify(String),
    /// Show a profile for `secs`, then go back.
    Preview { name: String, secs: u32 },
    /// A tool's status for the Base LED; `None` forgets the source. `background`: from work in
    /// the background of the source (see [`reported_status`]).
    SetStatus {
        source: String,
        status: Option<Status>,
        pid: Option<u32>,
        background: bool,
        detail: Option<masterhub_core::ipc::SessionDetail>,
    },
    /// An agent's own line for the session `source`; `None` clears it.
    SetNote { source: String, note: Option<masterhub_core::ipc::SessionNote> },
    /// Live surface (see [`crate::surface`]).
    Claim { claim: u64, name: String, controls: Controls, apps: Vec<String>, priority: i32, pid: Option<u32>, program: Option<String> },
    Release { claim: u64 },
    Backlight { claim: u64, level: Option<u8> },
    /// What OBS widgets show changed (see [`crate::obs`]).
    ObsChanged,
    /// A watched Home Assistant entity or the connection changed (see [`crate::homeassistant`]).
    HaChanged,
    /// An action from a client (`run_action`).
    RunAction { action: Action, value: Option<u8> },
    Frame { claim: u64, target: u8, jpeg: Arc<Vec<u8>> },
    Led { claim: u64, zone: LedZone, mode: Option<LedMode>, color: Option<Rgb>, brightness: Option<u8> },
    /// The state of every watched condition (see [`crate::conditions`]).
    Conditions(HashMap<Condition, bool>),
}

/// State shared with the IPC server.
#[derive(Default)]
pub struct Snapshot {
    pub config: Config,
    pub config_text: String,
    pub config_path: PathBuf,
    pub modules: Vec<ModuleState>,
    pub state: HubState,
    pub displays: BTreeMap<(String, u8), Arc<Vec<u8>>>,
    pub sessions: Vec<masterhub_core::ipc::SessionInfo>,
    pub claims: Vec<ClaimState>,
}

struct Module {
    info: ModuleInfo,
    firmware: Option<String>,
    tx: Sender<DeviceCmd>,
    keys: KeyTracker<KEY_COUNT>,
    knob_buttons: KeyTracker<3>,
    faders: Option<[u8; 5]>,
    /// What each display target currently shows.
    shown: HashMap<u8, Arc<Vec<u8>>>,
    // Physical targets held across claim changes. Dropped with the module on disconnect.
    question_down: std::collections::HashSet<u8>,
    // Dynamic controls wait for the matching image transfer. Coalesced frames never arm it.
    bindings: HashMap<u8, (String, Arc<std::sync::OnceLock<Instant>>)>,
    source_displays: HashMap<u8, masterhub_sessions::Display>,
    /// Where the module sits on its Base, once the Base is known.
    placement: Option<layout::Placement>,
    /// Serial of the Base the module sits on (a Base's own serial for a Base).
    base: Option<String>,
    /// A keypad turned 180° from the first keypad (`layout::key_turn`).
    key_turn: u16,
    needs_replug: bool,
}

/// The dial picker (`profile = "pick"`, `setup = "pick"`): turn to choose, press to switch.
struct Picker {
    setups: bool,
    items: Vec<String>,
    index: usize,
    until: Instant,
}

/// The dial held down while it has a `long_press` action.
struct DialHold {
    serial: String,
    since: Instant,
    fired: bool,
}

/// A key held down while it has a `long_press` action, with what was bound when it went down:
/// the page or profile may change before it comes up.
struct KeyHold {
    serial: String,
    index: u8,
    since: Instant,
    /// The long press ran, or the hold was called off: the release does nothing.
    fired: bool,
    press: Option<Action>,
    release: Option<Action>,
    long: Action,
}

/// A module flashing for `identify`.
struct Identify {
    serial: String,
    step: u8,
    due: Instant,
}

/// `preview_profile`: the profile to go back to.
struct Preview {
    shown: usize,
    back: usize,
    reason: Option<Reason>,
    until: Instant,
}

/// A merged key (`span`) on one keypad, for the hardware keys that show it.
struct Merged {
    face: Face,
    /// Columns and rows as they sit on the hardware.
    span: (u8, u8),
    /// The hardware keys showing it, without those a claim or another key took, each with its
    /// column and row in the merged key. The first one keeps the animation.
    cells: Vec<(u8, u8, u8)>,
}

struct Anim {
    frame: usize,
    due: Instant,
}

/// A tool that reports its status, such as a Claude Code session (`claude:<session id>`).
struct Reporter {
    status: Status,
    pid: Option<u32>,
    /// When it first reported, in `Controller::reports`.
    first: u64,
    /// When its status last changed, in `Controller::reports`.
    changed: u64,
    /// When its status last changed, in milliseconds since the epoch.
    changed_at: u64,
    /// When the Claude desktop app last showed it, for sessions of the app.
    view: Option<View>,
    /// When its key on the hub was last pressed, in milliseconds since the epoch (0: never).
    pressed: u64,
    /// Its session file said a prompt waits for the user at the last tick.
    waiting: bool,
    /// What Claude Code wrote about the session, re-read every tick (the name changes).
    file: Option<SessionFile>,
    /// Found in the session files rather than reported by a hook; its status follows the file
    /// until the first hook event.
    discovered: bool,
    /// Runs on another machine over SSH, known from the desktop app's session files only.
    remote: bool,
    /// When it last reported.
    reported: Instant,
    /// What it is doing (Claude Code sessions), from its last hook event that said so.
    detail: masterhub_core::ipc::SessionDetail,
    /// The agent's own line (`set_note`), cleared when its turn ends.
    note: Option<masterhub_core::ipc::SessionNote>,
}

/// A picture file at a size in pixels.
type PictureKey = (PathBuf, (u32, u32), ImageFit);

pub struct Controller {
    #[cfg(all(test, target_os = "linux"))]
    simulated_time: Option<Instant>,
    sources: sources::Sources,
    config: Config,
    config_path: PathBuf,
    config_mtime: Option<SystemTime>,
    renderer: Renderer,
    pictures: HashMap<PictureKey, Option<Rc<Picture>>>,
    modules: BTreeMap<String, Module>,
    profile: usize,
    /// The profile shown before the current one, for `back` outside a folder.
    previous_profile: Option<usize>,
    page: usize,
    folders: Vec<String>,
    /// Page and open folders of each keypad with pages of its own, by serial.
    lane_pages: HashMap<String, (usize, Vec<String>)>,
    /// Last orientation reported by each Base's sensor, by Base serial.
    sensor_horizontal: HashMap<String, bool>,
    /// Filters the sensor's passing readings out, per Base (see [`TiltFilter`]).
    tilt: HashMap<String, TiltFilter>,
    active_app: Option<String>,
    active_title: Option<String>,
    anims: HashMap<(String, u8), Anim>,
    stats: Stats,
    live: HashMap<Widget, LiveData>,
    actions: Sender<Request>,
    snapshot: Arc<Mutex<Snapshot>>,
    events: Arc<Broadcaster>,
    /// Tool status per source, with the process that reported it.
    statuses: HashMap<String, Reporter>,
    /// The Claude desktop app's sessions, for those it runs over SSH.
    desktop: crate::claude::desktop::DesktopSessions,
    /// Counts status reports, to order sessions that started at the same time.
    reports: u64,
    /// The first session shown on the session keys, when there are more sessions than keys
    /// (scrolled a page at a time).
    session_offset: usize,
    /// Advances every tick; animates working sessions.
    ticks: u32,
    /// Status on the Base LED, whether a flash is lit and when it toggles next.
    shown_status: Option<Status>,
    blink_on: bool,
    blink_due: Option<Instant>,
    /// Live-surface claims and who owns which control.
    claims: Claims,
    /// Claimed frames change fast: their `display` events go out at most every
    /// [`DISPLAY_EVERY`]; the newest is sent on the next tick.
    display_sent: HashMap<(String, u8), Instant>,
    display_pending: BTreeMap<(String, u8), Arc<Vec<u8>>>,
    /// A client's backlight level and its claim; the config's level otherwise.
    backlight: Option<(u64, u8)>,
    /// Active setup, manual choices and the hybrid pin.
    engine: Engine,
    /// Why the live profile is live.
    reason: Option<Reason>,
    /// `state.json` (none in tests).
    state_path: Option<PathBuf>,
    /// A dial card shown until the instant.
    card: Option<(LiveData, Instant)>,
    picker: Option<Picker>,
    dial_hold: Option<DialHold>,
    key_holds: Vec<KeyHold>,
    /// Stopwatches and countdowns by name (`""`: the unnamed one).
    timers: HashMap<String, timers::Timer>,
    /// When a visible running timer next shows another second.
    timer_due: Option<Instant>,
    /// The picker took the dial press; its release does nothing either.
    swallow_dial_up: bool,
    /// `pause`: controls run no actions.
    paused: bool,
    power: power::Power,
    /// The Base LED blinking on a setup change: colour, step, next step.
    setup_blink: Option<(Rgb, u8, Instant)>,
    identify: Option<Identify>,
    preview: Option<Preview>,
    /// When each widget was last sampled (`refresh`).
    sampled: HashMap<Widget, Instant>,
    /// Conditions of active faces and LED rules (see [`crate::conditions`]) and what they are.
    watched: Vec<crate::conditions::Watched>,
    conditions: HashMap<Condition, bool>,
}

/// Dial cards on a profile and on a setup change.
const PROFILE_CARD: Duration = Duration::from_millis(1500);
const SETUP_CARD: Duration = Duration::from_secs(2);
/// The dial picker closes when left alone this long.
const PICKER_IDLE: Duration = Duration::from_secs(10);
/// One on or off phase of the setup blink (twice on, twice off).
const SETUP_BLINK: Duration = Duration::from_millis(180);
/// One phase of the identify flash, and how many.
const IDENTIFY_PHASE: Duration = Duration::from_millis(250);
const IDENTIFY_STEPS: u8 = 8;

const DISPLAY_EVERY: Duration = Duration::from_millis(100);

const TICK: Duration = Duration::from_secs(1);
/// How long a Claude Code session stays `working` while its process is idle and nothing reports:
/// background agents report their tool calls, so a missed wake-up can't keep it blue forever.
const BACKGROUND_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Half period of the attention flash.
const BLINK: Duration = Duration::from_millis(500);

impl Controller {
    fn gesture_time(&self) -> Instant {
        #[cfg(all(test, target_os = "linux"))]
        if let Some(now) = self.simulated_time {
            return now;
        }
        Instant::now()
    }

    pub fn new(
        config: Config,
        config_text: String,
        config_path: PathBuf,
        actions: Sender<Request>,
        snapshot: Arc<Mutex<Snapshot>>,
        events: Arc<Broadcaster>,
        state_path: Option<PathBuf>,
    ) -> Self {
        {
            let mut s = snapshot.lock().unwrap();
            s.config = config.clone();
            s.config_text = config_text;
            s.config_path = config_path.clone();
        }
        if config.orientation.is_auto() {
            // The sensor reports only while the Base sits at a stand's angle, and only after a
            // few readings in a row (see `TiltFilter`).
            log::info!(
                "orientation = \"auto\": no tilt sensor reading yet, assuming landscape \
                 (set orientation in the config to pin it)"
            );
        }
        let engine = Engine::from_state(&state_path.as_deref().map(State::load).unwrap_or_default());
        let mut c = Self {
            sources: sources::Sources::default(),
            renderer: Renderer::new(config.font.as_deref()),
            config_mtime: mtime(&config_path),
            config,
            config_path,
            pictures: HashMap::new(),
            modules: BTreeMap::new(),
            profile: 0,
            previous_profile: None,
            page: 0,
            folders: Vec::new(),
            lane_pages: HashMap::new(),
            sensor_horizontal: HashMap::new(),
            tilt: HashMap::new(),
            active_app: None,
            active_title: None,
            anims: HashMap::new(),
            #[cfg(all(test, target_os = "linux"))]
            simulated_time: None,
            #[cfg(all(test, target_os = "linux"))]
            stats: Stats::default(),
            #[cfg(not(all(test, target_os = "linux")))]
            stats: Stats::new(),
            live: HashMap::new(),
            actions,
            snapshot,
            events,
            statuses: HashMap::new(),
            desktop: Default::default(),
            reports: 0,
            session_offset: 0,
            ticks: 0,
            shown_status: None,
            blink_on: true,
            blink_due: None,
            claims: Claims::default(),
            display_sent: HashMap::new(),
            display_pending: BTreeMap::new(),
            backlight: None,
            engine,
            reason: None,
            state_path,
            card: None,
            picker: None,
            dial_hold: None,
            key_holds: Vec::new(),
            timers: HashMap::new(),
            timer_due: None,
            swallow_dial_up: false,
            paused: false,
            power: power::Power::default(),
            setup_blink: None,
            identify: None,
            preview: None,
            sampled: HashMap::new(),
            watched: Vec::new(),
            conditions: HashMap::new(),
        };
        c.configure_idle();
        crate::obs::configure(&c.config.obs, c.config.uses_obs());
        crate::homeassistant::configure(&c.config.homeassistant, c.config.uses_homeassistant(), c.config.ha_entities());
        // Nothing focused yet: the fallback (the first profile of a legacy config), or the
        // manual setup's choice.
        if let Some((name, reason)) = c.engine.decide(&c.config, None) {
            c.profile = c.index_of(&name).unwrap_or(0);
            c.reason = Some(reason);
        }
        c.publish_state();
        c
    }

    pub fn run(mut self, rx: Receiver<Msg>) {
        let mut next_tick = Instant::now();
        loop {
            let now = Instant::now();
            let next_anim = self.anims.values().map(|a| a.due).chain(self.blink_due).chain(self.next_timer()).min();
            let deadline = next_anim.map_or(next_tick, |a| a.min(next_tick));
            match rx.recv_timeout(deadline.saturating_duration_since(now)) {
                Ok(msg) => self.handle(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            if now >= next_tick {
                next_tick = now + TICK;
                self.ticks = self.ticks.wrapping_add(1);
                self.check_config_file();
                self.check_pin_and_preview(now);
                self.prune_statuses();
                self.sample_widgets();
                self.watch_conditions();
                self.refresh_all();
                self.flush_displays();
            }
            self.advance_animations(now);
            self.advance_blink(now);
            self.advance_timers(now);
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Source { owner, method, events, reply } => {
                let result = self.sources.registry.apply(owner, method);
                if result.is_ok() {
                    self.sources.events.insert(owner, events);
                }
                let changed = matches!(result, Ok(masterhub_sessions::Accepted::Replaced { .. }));
                let _ = reply.send(result);
                if changed {
                    self.refresh_sources();
                }
            }
            Msg::SourceGone(owner) => {
                self.sources.events.remove(&owner);
                self.sources.registry.disconnect(owner);
                self.refresh_sources();
            }
            #[cfg(target_os = "linux")]
            Msg::DisplaySleep(wake) => self.display_sleep(wake),
            Msg::Connected { info, firmware, commands, needs_replug } => {
                let serial = info.serial.clone();
                self.modules.insert(
                    serial.clone(),
                    Module {
                        info,
                        firmware,
                        tx: commands,
                        keys: KeyTracker::default(),
                        knob_buttons: KeyTracker::default(),
                        faders: None,
                        shown: HashMap::new(),
                        question_down: Default::default(),
                        bindings: HashMap::new(),
                        source_displays: HashMap::new(),
                        placement: None,
                        base: None,
                        key_turn: 0,
                        needs_replug,
                    },
                );
                self.init_module(&serial);
                self.publish_modules();
            }
            Msg::Disconnected { serial } => {
                self.key_holds.retain(|h| h.serial != serial);
                self.power.disconnect(&serial);
                if let Some(m) = self.modules.remove(&serial) {
                    log::info!("{serial} disconnected");
                    if m.info.kind == ModuleKind::Base {
                        // Plugged in again later, it starts from landscape, as at startup.
                        self.tilt.remove(&serial);
                        self.sensor_horizontal.remove(&serial);
                    }
                    self.anims.retain(|(s, _), _| s != &serial);
                    self.snapshot.lock().unwrap().displays.retain(|(s, _), _| s != &serial);
                    self.publish_modules();
                }
            }
            Msg::Input { serial, report, at } => self.input(&serial, report, at),
            Msg::ActiveTitle(title) => {
                let changed = self.active_title.as_deref() != Some(&title);
                self.active_title = Some(title);
                if changed {
                    self.reclaim();
                }
            }
            // The GUI's own window: GTK uses the app ID, Tauri the binary name (openmasterhub[.exe]).
            Msg::ActiveApp(class) if class == GUI_APP_ID || class.to_ascii_lowercase().starts_with("openmasterhub") => {}
            Msg::ActiveApp(class) => {
                self.active_app = Some(class);
                self.reclaim();
                self.follow_focus();
            }
            Msg::ApplyConfig { config, text } => {
                self.config_mtime = mtime(&self.config_path);
                self.apply_config(*config, text);
            }
            Msg::SetProfile(name) => {
                if let Some(i) = self.index_of(&name) {
                    self.choose(i, Reason::Manual);
                }
            }
            Msg::ShowPage(name) => self.show_page(&name),
            Msg::Pause(paused) => {
                if self.paused != paused {
                    log::info!("control actions {}", if paused { "paused" } else { "resumed" });
                    self.paused = paused;
                    self.dial_hold = None;
                    self.call_off_key_holds();
                    self.publish_state();
                }
            }
            Msg::SetSetup(name) => self.set_setup(&name),
            Msg::Pin(profile) => {
                let i = match profile {
                    Some(name) => self.index_of(&name),
                    None => Some(self.profile),
                };
                if let Some(i) = i {
                    self.pin(i);
                }
            }
            Msg::ReleasePin => self.release_pin(),
            Msg::Identify(serial) => self.start_identify(serial),
            Msg::Preview { name, secs } => {
                let Some(i) = self.index_of(&name) else { return };
                let back = self.preview.take().map_or((self.profile, self.reason.clone()), |p| (p.back, p.reason));
                self.reason = Some(Reason::Action);
                self.switch_profile(i);
                let until = Instant::now() + Duration::from_secs(u64::from(secs.clamp(1, 300)));
                self.preview = Some(Preview { shown: i, back: back.0, reason: back.1, until });
            }
            Msg::SetStatus { source, status, pid, background, detail } => {
                log::debug!("status {source}: {status:?}{}", if background { " (background)" } else { "" });
                match status {
                    Some(status) => {
                        let file = pid.filter(|_| source.starts_with("claude:")).and_then(SessionFile::of);
                        let old = self.statuses.remove(&source);
                        let status = reported_status(old.as_ref().map(|r| r.status), status, background);
                        let mut r = old.unwrap_or_else(|| Reporter::new(status, pid, None, &mut self.reports));
                        r.set(status, &mut self.reports);
                        if let Some(d) = detail {
                            r.detail = d;
                        }
                        (r.pid, r.file, r.discovered, r.remote, r.reported) = (pid, file, false, false, Instant::now());
                        self.statuses.insert(source, r);
                    }
                    None => {
                        self.statuses.remove(&source);
                    }
                }
                self.update_status();
                self.refresh_sessions();
                self.publish_sessions();
            }
            Msg::SetNote { source, note } => {
                let Some(r) = self.statuses.get_mut(&source) else {
                    log::debug!("note for unknown session {source}");
                    return;
                };
                if r.note == note {
                    return;
                }
                log::debug!("session note changed for {source}");
                r.note = note;
                self.refresh_sessions();
                self.publish_sessions();
            }
            Msg::Claim { claim, name, controls, apps, priority, pid, program } => {
                log::info!("{name} claims {controls:?} (apps {apps:?}, priority {priority}) as #{claim}");
                let controls = crate::surface::expand(&controls);
                let c = Claim { name, controls, apps, priority, pid, program, frames: HashMap::new(), leds: HashMap::new() };
                self.claims.insert(claim, c);
                self.reclaim();
                self.publish_claim(claim);
                self.publish_claim_list();
            }
            Msg::Backlight { claim, level } => {
                self.backlight = level.map(|l| (claim, l.min(100)));
                self.send_backlight();
            }
            Msg::Release { claim } => {
                if self.backlight.is_some_and(|(c, _)| c == claim) {
                    self.backlight = None;
                    self.send_backlight();
                }
                if self.claims.remove(claim) {
                    log::info!("claim #{claim} released");
                    self.reclaim();
                    self.publish_claim_list();
                }
            }
            Msg::RunAction { action, value } => self.run_action(action, value, None),
            Msg::Conditions(states) => {
                self.conditions = states;
                let serials: Vec<String> = self.modules.keys().cloned().collect();
                for s in &serials {
                    if !self.is_base(s) {
                        self.send_leds(s);
                    }
                }
                self.apply_base_led();
                self.refresh_all();
                self.flush_displays();
            }
            Msg::ObsChanged => {
                crate::conditions::poke();
                for w in self.visible_widgets() {
                    if let Widget::Obs { show, name } = &w {
                        let live = crate::obs::live(*show, name.as_deref());
                        self.live.insert(w, live);
                    }
                }
                self.refresh_all();
                self.flush_displays();
            }
            Msg::HaChanged => {
                crate::conditions::poke();
                for w in self.visible_widgets() {
                    if let Widget::HomeAssistant { entity } = &w {
                        let live = crate::homeassistant::live(entity);
                        self.live.insert(w, live);
                    }
                }
                self.refresh_all();
                self.flush_displays();
            }
            Msg::Frame { claim, target, jpeg } => {
                let Some(c) = self.claims.get_mut(claim) else { return };
                c.frames.insert(target, jpeg);
                if self.claims.owner(Control::of_target(target)) == Some(claim) {
                    let module = if target == TARGET_DIAL { ModuleKind::Dial } else { ModuleKind::Keypad };
                    for serial in self.serials_of(module) {
                        let hw = if target == TARGET_DIAL { target } else { self.key_of(&serial, target) };
                        self.refresh_target(&serial, hw);
                    }
                }
            }
            Msg::Led { claim, zone, mode, color, brightness } => {
                let Some(c) = self.claims.get_mut(claim) else { return };
                let st = c.leds.entry(zone).or_default();
                st.mode = mode.or(st.mode);
                st.color = color.or(st.color);
                st.brightness = brightness.or(st.brightness);
                if self.claims.owner(Control::Led(zone)) == Some(claim) {
                    // Only this LED, only what changed: LED reports are slow (one per 4 ms).
                    self.send_one_led(zone, mode, color, brightness);
                }
            }
        }
    }

    // ───────────────────────────── live surface ─────────────────────────────

    fn send_backlight(&self) {
        for m in self.modules.values().filter(|m| matches!(m.info.kind, ModuleKind::Keypad | ModuleKind::Dial)) {
            let _ = m.tx.send(DeviceCmd::Backlight(self.backlight_of(m.info.kind)));
        }
    }

    /// A client's backlight level (for every screen), else the config's for this screen.
    fn backlight_of(&self, kind: ModuleKind) -> u8 {
        if self.power.asleep() { return 0; }
        let screen = if kind == ModuleKind::Dial { "dial" } else { "keypad" };
        self.backlight.map_or(self.config.backlight.of(screen), |(_, l)| l)
    }

    fn serials_of(&self, kind: ModuleKind) -> Vec<String> {
        self.modules.values().filter(|m| m.info.kind == kind).map(|m| m.info.serial.clone()).collect()
    }

    /// Decide again who owns which control and redraw what changed hands.
    fn reclaim(&mut self) {
        let changes = self.claims.recompute(self.active_app.as_deref(), self.active_title.as_deref());
        let mut zones = Vec::new();
        for ctl in &changes.controls {
            match *ctl {
                Control::Key(k) => {
                    for s in self.serials_of(ModuleKind::Keypad) {
                        let hw = self.key_of(&s, k);
                        self.anims.remove(&(s.clone(), hw));
                        self.refresh_target(&s, hw);
                    }
                }
                Control::Dial => {
                    for s in self.serials_of(ModuleKind::Dial) {
                        self.anims.remove(&(s.clone(), TARGET_DIAL));
                        self.refresh_target(&s, TARGET_DIAL);
                    }
                }
                Control::Led(z) => zones.push(z),
                // Inputs are routed as they come in.
                Control::Knob(_) | Control::Roller(_) | Control::Fader(_) => {}
            }
        }
        for z in zones {
            self.send_zone_leds(z);
        }
        if changes.controls.iter().any(|c| matches!(c, Control::Key(_) | Control::Dial)) {
            // A released key may show a widget again.
            self.sample_widgets();
        }
        for claim in changes.claims {
            self.publish_claim(claim);
        }
    }

    fn claim_state(&self, claim: u64) -> Option<ClaimState> {
        let c = self.claims.get(claim)?;
        let turn = |kind| self.serials_of(kind).first().map_or(0, |s| self.turn_for(s));
        Some(ClaimState {
            claim,
            name: c.name.clone(),
            active: self.claims.is_active(claim),
            owns: crate::surface::collect(&self.claims.owned_by(claim)),
            key_turn: turn(ModuleKind::Keypad),
            dial_turn: turn(ModuleKind::Dial),
            priority: Some(c.priority),
            apps: c.apps.clone(),
            pid: c.pid,
            program: c.program.clone(),
        })
    }

    fn publish_claim(&self, claim: u64) {
        let Some(state) = self.claim_state(claim) else { return };
        {
            let mut snap = self.snapshot.lock().unwrap();
            match snap.claims.iter_mut().find(|c| c.claim == claim) {
                Some(c) => *c = state.clone(),
                None => snap.claims.push(state.clone()),
            }
        }
        self.events.send(Event::Claim(state));
    }

    /// Every claim, after one was added or removed (`claims` event, `get_claims`).
    fn publish_claim_list(&self) {
        let list: Vec<ClaimState> = self.claims.ids().filter_map(|id| self.claim_state(id)).collect();
        self.snapshot.lock().unwrap().claims = list.clone();
        self.events.send(Event::Claims(list));
    }

    fn publish_claims(&self) {
        for id in self.claims.ids() {
            self.publish_claim(id);
        }
    }

    /// The LED state a claim set for `zone`, if a claim owns it.
    fn claimed_led(&self, zone: LedZone) -> Option<LedState> {
        let owner = self.claims.owner(Control::Led(zone))?;
        Some(self.claims.get(owner)?.leds.get(&zone).copied().unwrap_or_default())
    }

    /// Re-send the LEDs of the module that has `zone`.
    fn send_zone_leds(&mut self, zone: LedZone) {
        let kind = match zone {
            LedZone::Base => ModuleKind::Base,
            LedZone::Knob(_) => ModuleKind::Knob,
            LedZone::Fader(_) => ModuleKind::Fader,
        };
        if zone == LedZone::Base {
            self.apply_base_led();
            return;
        }
        for s in self.serials_of(kind) {
            self.send_leds(&s);
        }
    }

    fn send_one_led(&self, zone: LedZone, mode: Option<LedMode>, color: Option<Rgb>, brightness: Option<u8>) {
        let (kind, idx) = match zone {
            LedZone::Base => (ModuleKind::Base, 0),
            LedZone::Knob(i) => (ModuleKind::Knob, i),
            LedZone::Fader(i) => (ModuleKind::Fader, i),
        };
        let t = LedTarget::Index(idx);
        let mut reports = Vec::new();
        reports.extend(mode.and_then(|m| led_mode(kind, t, m)));
        reports.extend(color.and_then(|c| led_color(kind, t, c)));
        reports.extend(brightness.and_then(|b| led_brightness(kind, t, b)));
        if reports.is_empty() {
            return;
        }
        for m in self.modules.values().filter(|m| m.info.kind == kind) {
            self.output_leds(m, reports.clone());
        }
    }

    /// Send the newest claimed frames the app has not seen yet.
    fn flush_displays(&mut self) {
        for ((serial, target), jpeg) in std::mem::take(&mut self.display_pending) {
            self.display_sent.insert((serial.clone(), target), Instant::now());
            self.events.send(Event::Display(DisplayImage::new(&serial, target, &jpeg)));
        }
    }

    // ───────────────────────────── config ─────────────────────────────

    fn check_config_file(&mut self) {
        let m = mtime(&self.config_path);
        if m == self.config_mtime {
            return;
        }
        self.config_mtime = m;
        match std::fs::read_to_string(&self.config_path).map_err(anyhow::Error::from).and_then(|text| {
            let dir = self.config_path.parent().unwrap_or(std::path::Path::new("."));
            let config = Config::parse_unchecked(&text, dir)?;
            crate::actions::validate_config(&config)?;
            Ok((config, text))
        }) {
            Ok((config, text)) => {
                log::info!("{} changed, reloading", self.config_path.display());
                self.apply_config(config, text);
            }
            Err(e) => log::error!("not reloading {}: {e:#}", self.config_path.display()),
        }
    }

    fn apply_config(&mut self, config: Config, text: String) {
        let old_profile = self.profile_name().map(str::to_owned);
        let old_page = self.page_ref().map(|p| p.name.clone());
        if config.font != self.config.font {
            self.renderer = Renderer::new(config.font.as_deref());
        }
        let mut old_setup = self.engine.active(&self.config).name;
        let old_setups: Vec<String> = self.config.effective_setups().into_iter().map(|s| s.name).collect();
        crate::obs::configure(&config.obs, config.uses_obs());
        crate::homeassistant::configure(&config.homeassistant, config.uses_homeassistant(), config.ha_entities());
        self.config = config;
        self.sources.offsets.clear();
        self.configure_idle();
        // The active setup renamed (same place, a name that is new): keep it active.
        let new_setups: Vec<String> = self.config.effective_setups().into_iter().map(|s| s.name).collect();
        if !new_setups.contains(&old_setup)
            && old_setups.len() == new_setups.len()
            && let Some(i) = old_setups.iter().position(|n| *n == old_setup)
            && !old_setups.contains(&new_setups[i])
        {
            log::info!("setup {old_setup:?} renamed to {:?}", new_setups[i]);
            self.engine.setup = Some(new_setups[i].clone());
            if let Some(choice) = self.engine.manual.remove(&old_setup) {
                self.engine.manual.insert(new_setups[i].clone(), choice);
            }
            if let Some(p) = self.engine.pin.as_mut() {
                p.setup = new_setups[i].clone();
            }
            self.save_state();
            old_setup = new_setups[i].clone();
        }
        self.engine.sync(&self.config);
        self.update_status();
        self.pictures.clear();
        self.anims.clear();
        self.picker = None;
        self.preview = None;
        self.call_off_key_holds();
        // Keep the user where they were if that still exists (and the setup does); else what
        // the setup picks with nothing focused (the first profile of a legacy config).
        let setup_gone = self.engine.active(&self.config).name != old_setup;
        let kept = old_profile.and_then(|n| self.index_of(&n)).filter(|_| !setup_gone);
        self.profile = match kept {
            Some(i) => i,
            None => {
                let app = if setup_gone { self.active_app.clone() } else { None };
                match self.engine.decide(&self.config, app.as_deref()) {
                    Some((name, reason)) => {
                        self.reason = Some(reason);
                        self.index_of(&name).unwrap_or(0)
                    }
                    None => 0,
                }
            }
        };
        self.previous_profile = None;
        let pages = self.profile_ref().map(|p| p.pages.as_slice()).unwrap_or_default();
        self.page = old_page.and_then(|n| pages.iter().position(|p| p.name == n)).unwrap_or(0);
        let folders = self.profile_ref().map(|p| p.folders.clone()).unwrap_or_default();
        self.folders.retain(|f| folders.iter().any(|x| &x.name == f));
        let lanes: Vec<String> = self.lane_pages.keys().cloned().collect();
        for serial in lanes {
            let Some((n, fs)) = self.lane(&serial).map(|l| (l.pages.len(), l.folders.iter().map(|f| f.name.clone()).collect::<Vec<_>>()))
            else {
                self.lane_pages.remove(&serial);
                continue;
            };
            let (page, folders) = self.lane_pages.get_mut(&serial).unwrap();
            if *page >= n {
                *page = 0;
            }
            folders.retain(|f| fs.contains(f));
        }
        {
            let mut s = self.snapshot.lock().unwrap();
            s.config = self.config.clone();
            s.config_text = text;
        }
        let serials: Vec<String> = self.modules.keys().cloned().collect();
        for serial in serials {
            self.init_module(&serial);
        }
        self.events.send(Event::ConfigChanged);
        self.publish_state();
    }

    // ───────────────────────────── state ─────────────────────────────

    fn profile_ref(&self) -> Option<&masterhub_core::config::Profile> {
        self.config.profiles.get(self.profile)
    }

    fn profile_name(&self) -> Option<&str> {
        self.profile_ref().map(|p| p.name.as_str())
    }

    /// The keypad page or folder on screen.
    fn page_ref(&self) -> Option<&Page> {
        let p = self.profile_ref()?;
        match self.folders.last() {
            Some(f) => p.folders.iter().find(|x| &x.name == f),
            None => p.pages.get(self.page),
        }
    }

    /// The keypad page on screen, for base fall-through.
    fn view(&self) -> PageView<'_> {
        match self.folders.last() {
            Some(f) => PageView::Folder(f),
            None => PageView::Page(self.page),
        }
    }

    /// Key `index` (as numbered in the config) on keypad `serial`: its own page's, else pinned, the page's own, or
    /// inherited from a base. Under a merged key: that key.
    fn key_ref(&self, serial: &str, index: u8) -> Option<&masterhub_core::config::KeyConfig> {
        if let Some(lane) = self.lane(serial) {
            return lane.page_for(self.lane_view(serial))?.shown(index);
        }
        let setup = self.active_setup().name;
        self.config.key_at(self.profile_name()?, self.view(), Some(&setup), index)
    }

    /// The live profile's own controls for module `serial`, if it has any.
    fn lane(&self, serial: &str) -> Option<&ModuleConfig> {
        let kind = self.modules.get(serial)?.info.kind;
        self.config.module_of(self.profile_name()?, serial, kind)
    }

    /// The page on screen of a keypad with pages of its own.
    fn lane_view(&self, serial: &str) -> PageView<'_> {
        match self.lane_pages.get(serial) {
            Some((_, folders)) if !folders.is_empty() => PageView::Folder(folders.last().unwrap()),
            Some((page, _)) => PageView::Page(*page),
            None => PageView::Page(0),
        }
    }

    /// The dial module `serial` shows: its own, else the profile's.
    fn dial_for(&self, serial: &str) -> Option<&DialConfig> {
        match self.lane(serial) {
            Some(lane) => lane.dial.as_ref(),
            None => self.config.dial_of(self.profile_name()?),
        }
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.config.profiles.iter().position(|p| p.name == name)
    }

    fn active_setup(&self) -> Setup {
        self.engine.active(&self.config)
    }

    fn save_state(&self) {
        let Some(path) = &self.state_path else { return };
        if let Err(e) = self.engine.state().save(path) {
            log::warn!("saving {}: {e:#}", path.display());
        }
    }

    // ───────────────────────────── setups ─────────────────────────────

    /// The focused app changed: let the active setup pick (follow, hybrid without a pin).
    fn follow_focus(&mut self) {
        let setup = self.active_setup();
        if setup.mode() == SetupMode::Manual {
            return self.publish_state();
        }
        if self.engine.focus_releases(&self.config, self.active_app.as_deref()) {
            log::info!("focus changed: pin released");
            self.engine.pin = None;
        }
        if self.engine.pin_of(&setup).is_some() {
            return self.publish_state();
        }
        self.apply_decision(true);
    }

    /// Show what the active setup picks now. `card`: a dial card if the profile changes.
    fn apply_decision(&mut self, card: bool) {
        let Some((name, reason)) = self.engine.decide(&self.config, self.active_app.as_deref()) else {
            return self.publish_state();
        };
        let Some(target) = self.index_of(&name) else { return };
        self.reason = Some(reason);
        if target != self.profile {
            log::info!("focused {:?}: profile {name:?}", self.active_app);
            self.switch_profile(target);
            if card {
                self.profile_card();
            }
        } else {
            self.publish_state();
        }
    }

    /// Make a profile live by hand (`set_profile`, the picker) or by an action: follow setups
    /// until the focus changes, manual setups remember it, hybrid setups pin it.
    fn choose(&mut self, index: usize, by: Reason) {
        let setup = self.active_setup();
        let name = self.config.profiles[index].name.clone();
        match setup.mode() {
            SetupMode::Follow => self.reason = Some(by),
            SetupMode::Manual => {
                if self.engine.manual.get(&setup.name) != Some(&name) {
                    self.engine.manual.insert(setup.name.clone(), name);
                    self.save_state();
                }
                self.reason = Some(Reason::Manual);
            }
            SetupMode::Hybrid => return self.pin(index),
        }
        let changed = index != self.profile;
        self.switch_profile(index);
        if changed {
            self.profile_card();
        }
    }

    /// Hybrid setups: pin a profile over the app rules.
    fn pin(&mut self, index: usize) {
        let setup = self.active_setup();
        if setup.mode() != SetupMode::Hybrid {
            log::warn!("pin: setup {:?} is not hybrid", setup.name);
            return;
        }
        let name = self.config.profiles[index].name.clone();
        log::info!("{name:?} pinned in {:?}", setup.name);
        let since = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.engine.pin = Some(Pin { setup: setup.name, profile: name, since, at: Instant::now(), app: self.active_app.clone() });
        self.reason = Some(Reason::Pin);
        let changed = index != self.profile;
        self.switch_profile(index);
        if changed {
            self.profile_card();
        }
    }

    /// End the hybrid pin; the app rules take over again.
    fn release_pin(&mut self) {
        if self.engine.pin.take().is_some() {
            log::info!("pin released");
            self.apply_decision(true);
        }
    }

    fn set_setup(&mut self, name: &str) {
        if !self.config.effective_setups().iter().any(|s| s.name == name) {
            return log::warn!("no setup {name:?}");
        }
        if self.active_setup().name == name {
            return;
        }
        log::info!("setup {name:?}");
        self.engine.setup = Some(name.to_owned());
        self.engine.pin = None;
        self.picker = None;
        self.save_state();
        let before = self.profile;
        if let Some((p, reason)) = self.engine.decide(&self.config, self.active_app.as_deref())
            && let Some(i) = self.index_of(&p)
        {
            self.reason = Some(reason);
            self.switch_profile(i);
        }
        if before == self.profile {
            // Same profile, other setup: pinned keys and the state change.
            self.refresh_all();
            self.publish_state();
        }
        self.setup_feedback();
    }

    /// `profile = "next" | "prev" | "pick" | name`.
    fn profile_action(&mut self, which: &str) {
        let setup = self.active_setup();
        let current = self.profile_name().unwrap_or_default().to_owned();
        let list = setups::cycle_list(&setup);
        // A profile with exactly that name wins over the keywords.
        let target = match which {
            name if self.index_of(name).is_some() => Some(name.to_owned()),
            "next" => setups::step(&list, &current, 1, setups::wraps(&setup)),
            "prev" => setups::step(&list, &current, -1, setups::wraps(&setup)),
            "pick" if self.open_picker(false, list.clone(), &current) => return,
            "pick" => setups::step(&list, &current, 1, true),
            name => Some(name.to_owned()),
        };
        match target.and_then(|n| self.index_of(&n)) {
            Some(i) => self.choose(i, Reason::Action),
            None if !matches!(which, "next" | "prev" | "pick") => log::warn!("no profile {which:?}"),
            None => {}
        }
    }

    /// `setup = "next" | "prev" | "pick" | name`.
    fn setup_action(&mut self, which: &str) {
        let current = self.active_setup().name;
        let names: Vec<String> = self.config.effective_setups().into_iter().map(|s| s.name).collect();
        let target = match which {
            name if names.iter().any(|n| n == name) => Some(name.to_owned()),
            "next" => setups::step_setup(&self.config, &current, 1),
            "prev" => setups::step_setup(&self.config, &current, -1),
            "pick" if self.open_picker(true, names, &current) => return,
            "pick" => setups::step_setup(&self.config, &current, 1),
            name => Some(name.to_owned()),
        };
        if let Some(t) = target {
            self.set_setup(&t);
        }
    }

    fn pin_action(&mut self, a: PinAction) {
        match a {
            PinAction::Toggle if self.engine.pin_of(&self.active_setup()).is_some() => self.release_pin(),
            PinAction::Toggle => self.pin(self.profile),
            PinAction::Release => self.release_pin(),
        }
    }

    /// Timeout pins and profile previews that ran out.
    fn check_pin_and_preview(&mut self, now: Instant) {
        if self.engine.pin_expired(&self.config, now) {
            log::info!("pin timed out");
            self.engine.pin = None;
            self.apply_decision(true);
        }
        if self.preview.as_ref().is_some_and(|p| now >= p.until) {
            let p = self.preview.take().expect("checked");
            if self.profile == p.shown && p.back < self.config.profiles.len() {
                self.reason = p.reason;
                self.switch_profile(p.back);
            }
        }
    }

    // ───────────────────────────── feedback ─────────────────────────────

    fn feedback_on(&self, f: impl Fn(&masterhub_core::config::Feedback) -> Option<bool>) -> bool {
        self.config.app.feedback.as_ref().and_then(f) != Some(false)
    }

    fn setup_color(setup: &Setup) -> Rgb {
        setup.color.map_or(Rgb::new(0xff, 0xff, 0xff), |c| c.0)
    }

    /// Card on the dial after a profile change, in setups with `show_on_dial`.
    fn profile_card(&mut self) {
        let setup = self.active_setup();
        if setup.show_on_dial != Some(true) {
            return;
        }
        let card = LiveData::Card {
            caption: "Profile".into(),
            name: self.profile_name().unwrap_or_default().to_owned(),
            sub: format!("{} · {}", setup.name, setups::reason_text(self.reason.as_ref())),
            ring: Self::setup_color(&setup),
        };
        self.show_card(card, PROFILE_CARD);
    }

    /// After a setup change: a card on the dial and the Base LED blinking twice.
    fn setup_feedback(&mut self) {
        let setup = self.active_setup();
        let card = LiveData::Card {
            caption: "Setup".into(),
            name: setup.name.clone(),
            sub: format!("{} · {}", setups::mode_title(setup.mode()), self.profile_name().unwrap_or_default()),
            ring: Self::setup_color(&setup),
        };
        self.show_card(card, SETUP_CARD);
        if self.config.status.blink_on_setup && self.feedback_on(|f| f.led) && self.claims.owner(Control::Led(LedZone::Base)).is_none() {
            self.setup_blink = Some((Self::setup_color(&setup), 0, Instant::now()));
            self.advance_timers(Instant::now());
        }
    }

    fn show_card(&mut self, card: LiveData, how_long: Duration) {
        if !self.feedback_on(|f| f.dial) || self.claims.owner(Control::Dial).is_some() {
            return;
        }
        self.card = Some((card, Instant::now() + how_long));
        self.refresh_dials();
    }

    fn refresh_dials(&mut self) {
        for s in self.serials_of(ModuleKind::Dial) {
            self.refresh_target(&s, TARGET_DIAL);
        }
    }

    /// Open the dial picker; false when there is no dial to show it on.
    fn open_picker(&mut self, setups: bool, items: Vec<String>, current: &str) -> bool {
        if items.is_empty() || self.serials_of(ModuleKind::Dial).is_empty() || self.claims.owner(Control::Dial).is_some() {
            return false;
        }
        let index = items.iter().position(|x| x == current).unwrap_or(0);
        self.picker = Some(Picker { setups, items, index, until: Instant::now() + PICKER_IDLE });
        self.card = None;
        self.refresh_dials();
        true
    }

    /// What the picker shows on the dial.
    fn picker_card(&self, p: &Picker) -> LiveData {
        let setup = self.active_setup();
        let caption = if p.setups { "Setup".to_owned() } else { setup.name.clone() };
        LiveData::Card {
            caption,
            name: p.items[p.index].clone(),
            sub: format!("{} of {} · press to switch", p.index + 1, p.items.len()),
            ring: Self::setup_color(&setup),
        }
    }

    /// Dial input while the picker is open; whether it took it.
    fn picker_input(&mut self, event: &str) -> bool {
        let Some(p) = self.picker.as_mut() else { return false };
        p.until = Instant::now() + PICKER_IDLE;
        let n = p.items.len();
        match event {
            "cw" => p.index = (p.index + 1) % n,
            "ccw" => p.index = (p.index + n - 1) % n,
            "down" => {
                let p = self.picker.take().expect("open");
                self.swallow_dial_up = true;
                let choice = p.items[p.index].clone();
                if p.setups {
                    self.set_setup(&choice);
                } else if let Some(i) = self.index_of(&choice) {
                    self.choose(i, Reason::Manual);
                }
            }
            _ => return true,
        }
        self.refresh_dials();
        true
    }

    /// Start flashing a module.
    fn start_identify(&mut self, serial: String) {
        if !self.modules.contains_key(&serial) {
            return;
        }
        self.end_identify();
        self.identify = Some(Identify { serial, step: 0, due: Instant::now() });
        self.advance_timers(Instant::now());
    }

    fn end_identify(&mut self) {
        let Some(id) = self.identify.take() else { return };
        if self.modules.get(&id.serial).is_some_and(|m| m.info.kind == ModuleKind::Base) {
            self.apply_base_led();
        } else {
            self.send_leds(&id.serial);
            self.refresh_module(&id.serial);
        }
    }

    /// The earliest of the feedback timers.
    fn next_timer(&self) -> Option<Instant> {
        [
            self.card.as_ref().map(|c| c.1),
            self.picker.as_ref().map(|p| p.until),
            self.dial_hold.as_ref().filter(|h| !h.fired).map(|h| h.since + self.long_press()),
            self.key_holds.iter().filter(|h| !h.fired).map(|h| h.since + self.long_press()).min(),
            self.setup_blink.map(|b| b.2),
            self.power.deadline,
            self.timer_due,
            self.identify.as_ref().map(|i| i.due),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn advance_timers(&mut self, now: Instant) {
        self.check_idle(now);
        if self.card.as_ref().is_some_and(|c| now >= c.1) {
            self.card = None;
            self.refresh_dials();
        }
        if self.picker.as_ref().is_some_and(|p| now >= p.until) {
            self.picker = None;
            self.refresh_dials();
        }
        if self.claims.owner(Control::Dial).is_some() {
            self.dial_hold = None;
        }
        let long = self.long_press();
        self.advance_key_holds(now, long);
        if self.timer_due.is_some_and(|d| now >= d) {
            self.refresh_timers(now);
        }
        if let Some(h) = self.dial_hold.as_mut().filter(|h| !h.fired && now >= h.since + long) {
            h.fired = true;
            let serial = h.serial.clone();
            if let Some(a) = self.dial_for(&serial).and_then(|d| d.long_press.clone()) {
                self.run_action(a, None, None);
            }
        }
        if let Some((color, step, due)) = self.setup_blink.filter(|b| now >= b.2) {
            if step >= 4 || self.claims.owner(Control::Led(LedZone::Base)).is_some() {
                self.setup_blink = None;
                self.apply_base_led();
            } else {
                let c = if step % 2 == 0 { color } else { Rgb::default() };
                self.send_base_color(c);
                self.setup_blink = Some((color, step + 1, (due + SETUP_BLINK).max(now)));
            }
        }
        if let Some(id) = self.identify.as_ref().filter(|i| now >= i.due) {
            let (serial, step, due) = (id.serial.clone(), id.step, id.due);
            if step >= IDENTIFY_STEPS {
                self.end_identify();
            } else {
                self.identify = Some(Identify { serial: serial.clone(), step: step + 1, due: (due + IDENTIFY_PHASE).max(now) });
                self.identify_phase(&serial, step % 2 == 0);
            }
        }
    }

    /// One phase of the identify flash: lit, or what the module showed.
    fn identify_phase(&mut self, serial: &str, lit: bool) {
        let Some(kind) = self.modules.get(serial).map(|m| m.info.kind) else { return };
        match kind {
            ModuleKind::Keypad | ModuleKind::Dial => self.refresh_module(serial),
            _ => {
                let Some(m) = self.modules.get(serial) else { return };
                let mut reports = Vec::new();
                for i in 0..kind.led_count() {
                    let t = LedTarget::Index(i);
                    reports.extend(led_mode(kind, t, LedMode::Static));
                    reports.extend(led_color(kind, t, if lit { Rgb::new(0xff, 0xff, 0xff) } else { Rgb::default() }));
                    reports.extend(led_brightness(kind, t, 100));
                }
                self.output_leds(m, reports);
            }
        }
    }

    /// Set every Base light to one static colour (setup blink).
    fn send_base_color(&self, c: Rgb) {
        let t = LedTarget::Index(0);
        for m in self.bases() {
            let mut reports: Vec<Vec<u8>> = led_mode(ModuleKind::Base, t, LedMode::Static).into_iter().collect();
            reports.extend(led_color(ModuleKind::Base, t, c));
            reports.extend(led_brightness(ModuleKind::Base, t, 100));
            self.output_leds(m, reports);
        }
    }

    fn switch_profile(&mut self, index: usize) {
        if index >= self.config.profiles.len() {
            return;
        }
        if index != self.profile {
            self.previous_profile = Some(self.profile);
        }
        self.profile = index;
        self.page = 0;
        self.session_offset = 0;
        self.folders.clear();
        self.lane_pages.clear();
        self.anims.clear();
        let serials: Vec<String> = self.modules.keys().cloned().collect();
        for s in &serials {
            self.send_leds(s);
        }
        self.refresh_all();
        self.publish_state();
    }

    fn show_page(&mut self, name: &str) {
        let Some(p) = self.profile_ref() else { return };
        if let Some(i) = p.pages.iter().position(|x| x.name == name) {
            self.page = i;
            self.folders.clear();
        } else if p.folders.iter().any(|x| x.name == name) {
            self.folders = vec![name.to_owned()];
        } else {
            return;
        }
        self.anims.retain(|_, _| false);
        self.refresh_all();
        self.publish_state();
    }

    fn navigate(&mut self, action: &Action) -> bool {
        let Some(p) = self.profile_ref() else { return false };
        let n = p.pages.len().max(1);
        match action {
            Action::Page(which) => {
                self.page = match which.as_str() {
                    "next" => (self.page + 1) % n,
                    "prev" => (self.page + n - 1) % n,
                    name => match p.pages.iter().position(|x| x.name == name) {
                        Some(i) => i,
                        None => return true,
                    },
                };
                self.folders.clear();
            }
            Action::Folder(name) => self.folders.push(name.clone()),
            // Outside a folder: back to the profile shown before this one (the app's profile
            // after a pinned Claude key, or the one before the Claude app was focused), else
            // the profile of the focused app, else the default.
            Action::Back(_) if self.folders.is_empty() => {
                // Hybrid: going back ends the pin.
                self.engine.pin = None;
                // Nothing focused counts as an empty class, as before setups: a `*` pattern matches.
                let decided = self.engine.decide(&self.config, Some(self.active_app.as_deref().unwrap_or_default()));
                let app = decided.as_ref().and_then(|(n, _)| self.index_of(n)).unwrap_or(0);
                if let Some(t) = back_target(self.profile, self.previous_profile, app, self.config.profiles.len()) {
                    self.reason = match decided {
                        Some((_, r)) if t == app => Some(r),
                        _ => Some(Reason::Action),
                    };
                    self.switch_profile(t);
                }
                return true;
            }
            Action::Back(_) => {
                self.folders.pop();
            }
            Action::Profile(which) => {
                let which = which.clone();
                self.profile_action(&which);
                return true;
            }
            Action::Setup(which) => {
                let which = which.clone();
                self.setup_action(&which);
                return true;
            }
            Action::Pin(a) => {
                let a = *a;
                self.pin_action(a);
                return true;
            }
            Action::Cmd(_)
            | Action::Keys(_)
            | Action::Volume(_)
            | Action::Mute(_)
            | Action::Session(_)
            | Action::Sessions(_)
            | Action::Obs(_)
            | Action::Media(_)
            | Action::Timer(_) => return false,
            | Action::HomeAssistant(_) => return false,
        }
        self.anims.clear();
        self.refresh_all();
        self.publish_state();
        true
    }

    // ───────────────────────────── output ─────────────────────────────

    fn init_module(&mut self, serial: &str) {
        let Some(m) = self.modules.get_mut(serial) else { return };
        m.shown.clear();
        m.source_displays.clear();
        let kind = m.info.kind;
        if matches!(kind, ModuleKind::Keypad | ModuleKind::Dial) {
            let level = self.backlight_of(kind);
            let _ = self.modules[serial].tx.send(DeviceCmd::Backlight(level));
        }
        if self.power.asleep() {
            Self::lights_off(&self.modules[serial]);
            return;
        }
        self.send_leds(serial);
        self.refresh_module(serial);
    }

    /// LED colours of module `serial`: global, with the active profile's overrides (its bases'
    /// first) and then the module's own applied per field.
    fn leds_for(&self, serial: &str) -> Leds {
        match self.profile_name() {
            Some(p) => self.config.leds_for(p, serial),
            None => self.config.leds.clone(),
        }
    }

    fn send_leds(&self, serial: &str) {
        self.apply_leds(serial, false);
    }

    fn apply_leds(&self, serial: &str, restoring: bool) {
        let Some(m) = self.modules.get(serial) else { return };
        let kind = m.info.kind;
        // A setup blink or identify flash is running; it restores the LEDs when done.
        if (kind == ModuleKind::Base && self.setup_blink.is_some()) || self.identify.as_ref().is_some_and(|i| i.serial == serial) {
            return;
        }
        let leds = self.leds_for(serial);
        let rules = self.led_rules(&leds, serial);
        let colors = match kind {
            ModuleKind::Base => self.status_color().or(leds.base).map(masterhub_core::config::OneOrMany::One),
            ModuleKind::Fader => leds.fader.clone(),
            ModuleKind::Knob => leds.knob.clone(),
            _ => return,
        };
        let name = match kind {
            ModuleKind::Base => "base",
            ModuleKind::Knob => "knob",
            _ => "fader",
        };
        let mut reports = Vec::new();
        for i in 0..kind.led_count() {
            let t = LedTarget::Index(i);
            let zone = match kind {
                ModuleKind::Base => LedZone::Base,
                ModuleKind::Knob => LedZone::Knob(i),
                _ => LedZone::Fader(i),
            };
            let claimed = self.claimed_led(zone);
            // Sleep forced Off. A brightness-only claim needs the configured
            // mode and colour underneath it again before applying its level.
            if let Some(st) = claimed.filter(|s| !restoring || s.mode.is_some() || s.color.is_some()) {
                // Only what the claim set; a colour alone means a static colour.
                let mode = st.mode.or(st.color.map(|_| LedMode::Static));
                reports.extend(mode.and_then(|m| led_mode(kind, t, m)));
                reports.extend(st.color.and_then(|c| led_color(kind, t, c)));
                reports.extend(st.brightness.and_then(|b| led_brightness(kind, t, b)));
                continue;
            }
            let mut brightness = leds.brightness.as_ref().and_then(|b| b.level(name, i));
            let mut color = colors.as_ref().and_then(|c| c.get(i as usize));
            let claimed_level = claimed.and_then(|s| s.brightness);
            brightness = claimed_level.or(brightness);
            // A tool status (Claude Code) on the Base wins over rules.
            let status = kind == ModuleKind::Base && self.status_color().is_some();
            if let Some(r) = self.active_rule(&rules, zone).filter(|_| !status) {
                color = r.color.or(color);
                brightness = claimed_level.or(r.brightness).or(brightness);
                if let Some(effect) = r.effect.filter(|e| *e != LedEffect::Static) {
                    match (effect, brightness) {
                        (LedEffect::Off, _) | (_, Some(0)) => reports.extend(led_mode(kind, t, LedMode::Off)),
                        (e, b) => {
                            reports.extend(led_mode(kind, t, led_mode_of(e)));
                            reports.extend(color.and_then(|c| led_color(kind, t, c.0)));
                            reports.extend(led_brightness(kind, t, b.unwrap_or(100)));
                        }
                    }
                    continue;
                }
            }
            match (color, brightness) {
                // Brightness 0 turns the LED off, with or without a colour.
                (_, Some(0)) => reports.extend(led_mode(kind, t, LedMode::Off)),
                (Some(c), b) => {
                    reports.extend(led_mode(kind, t, LedMode::Static));
                    reports.extend(led_color(kind, t, c.0));
                    reports.extend(led_brightness(kind, t, b.unwrap_or(100)));
                }
                // No colour: the power-on colour cycle, dimmed (also brings it back from off or
                // from a colour another profile set).
                (None, b) => {
                    reports.extend(led_mode(kind, t, LedMode::POWER_ON));
                    reports.extend(led_brightness(kind, t, b.unwrap_or(100)));
                }
            }
        }
        if reports.is_empty() {
            return;
        }
        self.output_leds(m, reports);
    }

    // ───────────────────────────── tool status ─────────────────────────────

    /// The status colour on the Base right now (dark in the off phase of a flash).
    fn status_color(&self) -> Option<Color> {
        let st = self.shown_status?;
        let c = &self.config.status;
        Some(match st {
            Status::Attention if !self.blink_on => Color(Rgb::default()),
            Status::Attention => c.attention,
            Status::Ready => c.ready,
            Status::Working => c.working,
        })
    }

    /// Show the most urgent status of all sources on the Base, and flash while any source
    /// needs attention (the Base and session keys flash together).
    fn update_status(&mut self) {
        let external = self.sources.registry.needs_attention(self.config.status.enabled && self.config.status.source_attention);
        let attention = external || self.statuses.values().any(|r| r.status == Status::Attention);
        // A finished session you have checked needs nothing from you.
        if attention != self.blink_due.is_some() {
            self.blink_on = true;
            self.blink_due = attention.then(|| Instant::now() + BLINK);
        }
        let top = if external {
            Some(Status::Attention)
        } else if self.config.status.enabled {
            self.statuses.values().filter(|r| !r.checked()).map(|r| r.status).max()
        } else {
            None
        };
        if top == self.shown_status {
            return;
        }
        log::info!("base status: {top:?}");
        self.shown_status = top;
        self.apply_base_led();
    }

    /// Show the Base light: a claim's, the status colour, the configured colour, or the
    /// firmware's cycling.
    fn apply_base_led(&self) {
        for serial in self.bases().map(|m| m.info.serial.clone()).collect::<Vec<_>>() {
            if !self.base_busy(&serial) {
                self.apply_base_led_to(&serial);
            }
        }
    }

    fn apply_base_led_to(&self, serial: &str) {
        let leds = self.leds_for(serial);
        let plain = leds.base.is_none()
            && leds.brightness.as_ref().and_then(|b| b.level("base", 0)).is_none()
            && self.active_rule(&self.led_rules(&leds, serial), LedZone::Base).is_none();
        if self.shown_status.is_none() && plain && self.claimed_led(LedZone::Base).is_none() {
            // No Base colour or brightness configured: back to the power-on colour cycle.
            if let Some(m) = self.modules.get(serial) {
                let t = LedTarget::Index(0);
                let mut reports: Vec<Vec<u8>> = led_mode(ModuleKind::Base, t, LedMode::POWER_ON).into_iter().collect();
                reports.extend(led_brightness(ModuleKind::Base, t, 100));
                self.output_leds(m, reports);
            }
        } else {
            self.send_leds(serial);
        }
    }

    /// The setup blink or an identify flash is using the light of the Base `serial`.
    fn base_busy(&self, serial: &str) -> bool {
        self.setup_blink.is_some() || self.identify.as_ref().is_some_and(|i| i.serial == serial)
    }

    fn advance_blink(&mut self, now: Instant) {
        let Some(due) = self.blink_due.filter(|d| *d <= now) else { return };
        self.blink_on = !self.blink_on;
        self.blink_due = Some((due + BLINK).max(now));
        if self.shown_status == Some(Status::Attention)
            && self.claims.owner(Control::Led(LedZone::Base)).is_none()
            && let Some(c) = self.status_color()
        {
            for m in self.bases().filter(|m| !self.base_busy(&m.info.serial)) {
                let reports = led_color(ModuleKind::Base, LedTarget::Index(0), c.0).into_iter().collect();
                self.output_leds(m, reports);
            }
        }
        self.refresh_sessions();
    }

    /// Forget sources whose process has exited without clearing its status, and re-read the
    /// session files of the others.
    fn prune_statuses(&mut self) {
        let before = self.statuses.len();
        self.statuses.retain(|source, r| {
            let alive = r.pid.is_none_or(process_alive);
            if !alive {
                log::info!("status {source}: process gone");
            }
            alive
        });
        let mut changed = self.statuses.len() != before;
        for (source, r) in &mut self.statuses {
            if let Some(pid) = r.pid.filter(|_| source.starts_with("claude:") && !r.discovered) {
                r.file = SessionFile::of(pid);
                let idle = r.file.as_ref().is_some_and(|f| f.status.as_deref() == Some("idle"));
                if waited_too_long(r.status, idle, r.reported.elapsed()) {
                    log::info!("status {source}: idle and silent for {BACKGROUND_TIMEOUT:?}, ready");
                    changed |= r.set(Status::Ready, &mut self.reports);
                }
                // Claude Code marks its file while a prompt or dialog waits for you, including
                // ones no hook reports; follow it until the next hook event says otherwise.
                let waiting = r.file.as_ref().is_some_and(SessionFile::waiting);
                if let Some(status) = file_wait(r.status, r.waiting, waiting, r.file.as_ref().map(SessionFile::status)) {
                    log::info!("status {source}: session file {}", if waiting { "waits for you" } else { "no longer waits" });
                    changed |= r.set(status, &mut self.reports);
                }
                r.waiting = waiting;
            }
        }
        for (pid, file) in SessionFile::running() {
            let source = format!("claude:{}", file.session_id.as_deref().unwrap_or_default());
            match self.statuses.get_mut(&source) {
                Some(r) if !r.discovered => {}
                Some(r) => {
                    changed |= r.set(file.status(), &mut self.reports);
                    r.file = Some(file);
                }
                None => {
                    log::info!("found Claude Code session {source} (pid {pid})");
                    let mut r = Reporter::new(file.status(), Some(pid), Some(file), &mut self.reports);
                    r.discovered = true;
                    self.statuses.insert(source, r);
                    changed = true;
                }
            }
        }
        changed |= self.follow_remote_sessions();
        // Sessions of the desktop app count as checked once it has shown them.
        let views = self.desktop.views();
        for (source, r) in &mut self.statuses {
            let view = source.strip_prefix("claude:").and_then(|id| views.get(id)).copied();
            if r.view != view {
                let was = r.checked();
                r.view = view;
                if r.checked() != was {
                    log::info!("status {source}: {}", if was { "not checked" } else { "checked" });
                    changed = true;
                }
            }
        }
        if changed {
            self.update_status();
        }
        // Names come from the session files and change at any time.
        self.publish_sessions();
    }

    /// Tell clients about the open sessions when anything about them changed.
    fn publish_sessions(&mut self) {
        let list: Vec<masterhub_core::ipc::SessionInfo> = self
            .sessions()
            .into_iter()
            .enumerate()
            .filter_map(|(slot, r)| {
                let source = self.statuses.iter().find(|(_, x)| std::ptr::eq(*x, r)).map(|(s, _)| s.clone())?;
                Some(masterhub_core::ipc::SessionInfo {
                    slot: slot as u8,
                    source,
                    name: r.file.as_ref().and_then(SessionFile::title).unwrap_or_else(|| "Claude".to_owned()),
                    status: r.status,
                    since: r.changed_at,
                    detail: r.detail.clone(),
                    note: r.note.clone(),
                })
            })
            .collect();
        let mut snap = self.snapshot.lock().unwrap();
        if snap.sessions != list {
            snap.sessions = list.clone();
            drop(snap);
            self.events.send(Event::Sessions(list));
        }
    }

    /// Add, update and drop the sessions the desktop app runs over SSH; whether any changed.
    fn follow_remote_sessions(&mut self) -> bool {
        let remote = self.desktop.remote();
        let mut changed = false;
        for s in &remote {
            match self.statuses.get_mut(&s.source) {
                // Its hooks reach this service after all.
                Some(r) if !r.remote => {}
                Some(r) => {
                    changed |= r.set(s.status, &mut self.reports) || r.file.as_ref() != Some(&s.file);
                    r.file = Some(s.file.clone());
                }
                None => {
                    log::info!("found remote Claude Code session {} ({})", s.source, s.file.title().unwrap_or_default());
                    let mut r = Reporter::new(s.status, None, Some(s.file.clone()), &mut self.reports);
                    (r.discovered, r.remote) = (true, true);
                    self.statuses.insert(s.source.clone(), r);
                    changed = true;
                }
            }
        }
        let before = self.statuses.len();
        self.statuses.retain(|source, r| !r.remote || remote.iter().any(|s| &s.source == source));
        changed || self.statuses.len() != before
    }

    // ───────────────────────────── Claude Code sessions ─────────────────────────────

    /// Open Claude Code sessions in the configured order (`[status] sort`).
    fn sessions(&self) -> Vec<&Reporter> {
        let mut v: Vec<&Reporter> =
            self.statuses.iter().filter(|(source, _)| source.starts_with("claude:")).map(|(_, r)| r).collect();
        sort_sessions(&mut v, self.config.status.sort);
        v
    }

    /// How many session keys are on screen: one past the highest slot shown, 0 with none.
    fn session_slots(&self) -> usize {
        let slots = self.visible_widgets().into_iter().filter_map(|w| match w {
            Widget::ClaudeSession { slot } => Some(usize::from(slot) + 1),
            _ => None,
        });
        slots.max().unwrap_or(0)
    }

    /// What a session key shows; `None` for an empty slot.
    fn session_live(&self, slot: u8, slots: usize) -> Option<LiveData> {
        let sessions = self.sessions();
        let offset = page_start(self.session_offset, sessions.len(), slots);
        let r = *sessions.get(offset + usize::from(slot))?;
        let c = &self.config.status;
        let (color, frame) = match r.status {
            Status::Attention => (c.attention, u32::from(!self.blink_on)),
            Status::Ready => (c.ready, 0),
            Status::Working => (c.working, self.ticks),
        };
        let name = r.file.as_ref().and_then(SessionFile::title).unwrap_or_else(|| "Claude".to_owned());
        // Arrows on the first and last key when sessions are scrolled off; in the attention
        // colour when one of those waits for you.
        let arrow = |off: &[&Reporter]| {
            let urgent = off.iter().any(|r| r.status == Status::Attention);
            (!off.is_empty()).then_some(if urgent { c.attention.0 } else { Rgb::new(0xff, 0xff, 0xff) })
        };
        let above = if slot == 0 { arrow(&sessions[..offset]) } else { None };
        let last = usize::from(slot) + 1 == slots;
        let below = if last { arrow(&sessions[(offset + slots).min(sessions.len())..]) } else { None };
        // The dial shows what it is doing: the agent's own words, else its current tool.
        let doing = r.note.as_ref().map(|n| n.text.clone()).or_else(|| r.detail.doing.clone());
        let progress = r.note.as_ref().and_then(masterhub_core::ipc::SessionNote::fraction);
        Some(LiveData::Session { name, status: r.status, color: color.0, frame, checked: r.checked(), above, below, doing, progress })
    }

    /// Redraw session keys after a status change or a flash, if any are on screen.
    fn refresh_sessions(&mut self) {
        let slots: Vec<Widget> =
            self.visible_widgets().into_iter().filter(|w| matches!(w, Widget::ClaudeSession { .. })).collect();
        if slots.is_empty() {
            return;
        }
        let count = self.session_slots();
        for w in slots {
            self.set_session_live(w, count);
        }
        self.refresh_all();
    }

    /// `slots`: [`Self::session_slots`].
    fn set_session_live(&mut self, w: Widget, slots: usize) {
        let Widget::ClaudeSession { slot } = w else { return };
        match self.session_live(slot, slots) {
            Some(live) => self.live.insert(w, live),
            None => self.live.remove(&w),
        };
    }

    /// Scroll the session keys a page `next` or `prev`, stopping at either end.
    fn scroll_sessions(&mut self, dir: &str) {
        let (total, slots) = (self.sessions().len(), self.session_slots());
        let offset = page_start(self.session_offset, total, slots);
        let to = match dir {
            "prev" => offset.saturating_sub(slots),
            _ => page_start(offset + slots, total, slots),
        };
        if to != self.session_offset {
            log::debug!("sessions {}..{} of {total}", to + 1, (to + slots).min(total));
            self.session_offset = to;
            self.refresh_sessions();
        }
    }

    /// Bring up the session in `slot`, off the controller thread; that checks it.
    fn bring_up(&mut self, slot: u8) {
        let sessions = self.sessions();
        let offset = page_start(self.session_offset, sessions.len(), self.session_slots());
        let Some(r) = sessions.get(offset + usize::from(slot)).copied() else { return };
        let (pid, file) = (r.pid, r.file.clone());
        let source = self.statuses.iter().find(|(_, x)| std::ptr::eq(*x, r)).map(|(s, _)| s.clone());
        std::thread::spawn(move || crate::claude::bring_up(pid, file.as_ref()));
        if let Some(r) = source.and_then(|s| self.statuses.get_mut(&s)) {
            r.pressed = now_ms();
            self.update_status();
            self.refresh_sessions();
        }
    }

    /// The connected Bases, in USB order (controller, then port path): the first is the main one.
    fn bases(&self) -> impl Iterator<Item = &Module> {
        let mut bases: Vec<&Module> = self.modules.values().filter(|m| m.info.kind == ModuleKind::Base).collect();
        bases.sort_by(|a, b| (&a.info.usb_bus, &a.info.usb_ports, &a.info.serial).cmp(&(&b.info.usb_bus, &b.info.usb_ports, &b.info.serial)));
        bases.into_iter()
    }

    fn is_base(&self, serial: &str) -> bool {
        self.modules.get(serial).is_some_and(|m| m.info.kind == ModuleKind::Base)
    }

    /// Rotation of a Base on the desk: from its orientation in the config (its own `[[base]]` one,
    /// else the global one), or for `auto` from its tilt sensor. The main Base's when the
    /// module's Base is not known.
    fn base_rotation(&self, base: Option<&str>) -> u16 {
        let main = self.bases().next().map(|m| m.info.serial.as_str());
        let Some(base) = base.or(main) else { return self.config.orientation.rotation(None) };
        self.config.orientation_of(base).rotation(self.sensor_horizontal.get(base).copied())
    }

    fn refresh_all(&mut self) {
        let serials: Vec<String> = self.modules.keys().cloned().collect();
        for s in serials {
            self.refresh_module(&s);
        }
    }

    fn refresh_module(&mut self, serial: &str) {
        let Some(kind) = self.modules.get(serial).map(|m| m.info.kind) else { return };
        match kind {
            ModuleKind::Keypad => {
                for i in 0..KEY_COUNT as u8 {
                    // The first of a merged key's screens draws the others too.
                    if self.identify_lit(serial) || self.merged_at(serial, i).is_none_or(|m| m.cells[0].0 == i) {
                        self.refresh_target(serial, i);
                    }
                }
            }
            ModuleKind::Dial => self.refresh_target(serial, TARGET_DIAL),
            _ => {}
        }
    }

    /// What display `target` (a hardware key, or the dial) of module `serial` shows.
    fn face_for(&self, serial: &str, target: u8) -> Option<Face> {
        let on = |c: &Condition| self.conditions.get(c).copied().unwrap_or(false);
        if target == TARGET_DIAL {
            self.dial_for(serial).map(|d| d.face_now(on))
        } else {
            self.key_ref(serial, self.key_of(serial, target)).map(|k| k.face_now(on))
        }
    }

    /// The merged key hardware key `target` shows part of, if it does.
    fn merged_at(&self, serial: &str, target: u8) -> Option<Merged> {
        if target == TARGET_DIAL {
            return None;
        }
        let key = self.key_ref(serial, self.key_of(serial, target)).filter(|k| k.is_merged())?;
        let (cols, rows) = key.span();
        let last = key.index + (rows - 1) * KEY_COLS + cols - 1;
        // On a turned keypad the config's last key is the hardware's first.
        let first = self.key_of(serial, key.index).min(self.key_of(serial, last));
        let cells: Vec<_> = (0..rows)
            .flat_map(|row| (0..cols).map(move |col| (first + row * KEY_COLS + col, col, row)))
            .filter(|&(hw, ..)| {
                let index = self.key_of(serial, hw);
                self.claims.owner(Control::Key(index)).is_none() && self.key_ref(serial, index).is_some_and(|k| std::ptr::eq(k, key))
            })
            .collect();
        let on = |c: &Condition| self.conditions.get(c).copied().unwrap_or(false);
        cells.iter().any(|c| c.0 == target).then(|| Merged { face: key.face_now(on), span: (cols, rows), cells })
    }

    /// `identify` has the screens of module `serial` lit now.
    fn identify_lit(&self, serial: &str) -> bool {
        self.identify.as_ref().is_some_and(|i| i.serial == serial && i.step % 2 == 1)
    }

    /// Hardware key `hw` of keypad `serial` as the config, claims and clients number it (and
    /// back: the mapping is its own inverse).
    fn key_of(&self, serial: &str, hw: u8) -> u8 {
        layout::key_index(hw, self.modules.get(serial).map_or(0, |m| m.key_turn))
    }

    /// LED rules of module `serial` in the live profile, after those `knob_mute_red` implies
    /// (so rules win).
    fn led_rules(&self, leds: &Leds, serial: &str) -> Vec<LedRule> {
        let mut rules = Vec::new();
        if leds.knob_mute_red == Some(true)
            && let Some(p) = self.profile_name()
        {
            for i in 0..3 {
                let knob = match self.lane(serial) {
                    Some(lane) => lane.knobs.iter().find(|k| k.index == i),
                    None => self.config.knob_of(p, i),
                };
                let target = knob.and_then(|k| [&k.cw, &k.ccw].into_iter().flatten().find_map(|a| match a {
                    Action::Volume(v) => Some(v.target.clone()),
                    _ => None,
                }));
                if let Some(t) = target {
                    rules.push(LedRule {
                        when: Condition::Muted(t),
                        led: OneOrMany::One(LedZone::Knob(i)),
                        color: leds.knob_mute_color.or_else(|| Color::parse("#ff0000")),
                        effect: None,
                        brightness: None,
                    });
                }
            }
        }
        rules.extend(leds.rules.iter().flatten().cloned());
        rules
    }

    /// The last rule for `zone` whose condition holds now.
    fn active_rule(&self, rules: &[LedRule], zone: LedZone) -> Option<LedRule> {
        rules.iter().rev().find(|r| r.zones().contains(&zone) && self.conditions.get(&r.when) == Some(&true)).cloned()
    }

    /// Tell the conditions thread what the keys, the dial and the LEDs of the live profile
    /// depend on, when that changed.
    fn watch_conditions(&mut self) {
        let setup = self.active_setup().name;
        let p = self.profile_name().unwrap_or_default();
        let mut conds: Vec<Condition> =
            (0..KEY_COUNT as u8).filter_map(|i| self.config.key_at(p, self.view(), Some(&setup), i)?.when.clone()).collect();
        conds.extend(self.config.dial_of(p).and_then(|d| d.when.clone()));
        // Modules with controls of their own.
        for (serial, m) in self.modules.iter().filter(|(s, _)| self.lane(s).is_some()) {
            match m.info.kind {
                ModuleKind::Keypad => {
                    conds.extend((0..KEY_COUNT as u8).filter_map(|i| self.key_ref(serial, i).and_then(|k| k.when.clone())))
                }
                ModuleKind::Dial => conds.extend(self.dial_for(serial).and_then(|d| d.when.clone())),
                _ => {}
            }
        }
        // LED rules of the profile, and of modules with lights of their own.
        conds.extend(self.led_rules(&self.leds_for(""), "").into_iter().map(|r| r.when));
        for serial in self.modules.keys() {
            conds.extend(self.led_rules(&self.leds_for(serial), serial).into_iter().map(|r| r.when));
        }
        let mut watched: Vec<crate::conditions::Watched> = Vec::new();
        for c in conds {
            if watched.iter().any(|(w, _)| *w == c) {
                continue;
            }
            let target = match &c {
                Condition::Muted(t) => self.audio_target(t),
                _ => None,
            };
            watched.push((c, target));
        }
        if watched != self.watched {
            self.watched = watched.clone();
            crate::conditions::watch(watched);
        }
    }

    fn picture(&mut self, path: &std::path::Path, size: (u32, u32), fit: ImageFit) -> Option<Rc<Picture>> {
        self.pictures
            .entry((path.to_owned(), size, fit))
            .or_insert_with(|| match load_picture_area(path, size, fit) {
                Ok(p) => Some(Rc::new(p)),
                Err(e) => {
                    log::error!("{e:#}");
                    None
                }
            })
            .clone()
    }

    /// Render one display target and send it if it changed; a merged key on all its screens.
    fn refresh_target(&mut self, serial: &str, target: u8) {
        if self.power.asleep() { return; }
        let size = if target == TARGET_DIAL { DIAL_SIZE } else { KEY_SIZE };
        if self.identify_lit(serial) {
            let lit = Face { background: Color::parse("#ffffff"), ..Default::default() };
            match self.renderer.render(&lit, size, None, None, 0) {
                Ok(j) => self.show(serial, target, Arc::new(j), false),
                Err(e) => log::error!("rendering: {e:#}"),
            }
            return;
        }
        let ctl = if target == TARGET_DIAL { target } else { self.key_of(serial, target) };
        if let Some(owner) = self.claims.owner(Control::of_target(ctl)) {
            self.anims.remove(&(serial.to_owned(), target));
            let frame = self.claims.get(owner).and_then(|c| c.frames.get(&ctl).cloned());
            let binding = frame.as_ref().and_then(|_| self.question_binding(owner));
            // Nothing pushed yet: blank, rather than the config's face under it.
            let jpeg = match frame {
                Some(f) => f,
                None => match self.renderer.render(&Face::default(), size, None, None, 0) {
                    Ok(j) => Arc::new(j),
                    Err(e) => return log::error!("rendering: {e:#}"),
                },
            };
            self.show_bound(serial, target, jpeg, true, binding);
            return;
        }
        if target == TARGET_DIAL {
            let card = match (&self.picker, &self.card) {
                (Some(p), _) => Some(self.picker_card(p)),
                (None, Some((c, _))) => Some(c.clone()),
                (None, None) => None,
            };
            if let Some(card) = card {
                self.anims.remove(&(serial.to_owned(), target));
                let turn = self.turn_for(serial);
                match self.renderer.render(&Face::default(), size, None, Some(&card), turn) {
                    Ok(j) => self.show(serial, target, Arc::new(j), false),
                    Err(e) => log::error!("rendering: {e:#}"),
                }
                return;
            }
        }
        let turn = self.turn_for(serial);
        let merged = self.merged_at(serial, target);
        // A merged key animates as one, whichever of its screens is refreshed.
        let lead = merged.as_ref().map_or(target, |m| m.cells[0].0);
        let (face, px) = match &merged {
            Some(m) => (m.face.clone(), render::merged_px(m.span, turn)),
            None => (self.face_for(serial, target).unwrap_or_default(), (size, size)),
        };
        let fit = face.fit.unwrap_or_default();
        let picture = face.image.as_ref().and_then(|p| self.picture(p, px, fit));
        let frame = match picture.as_deref() {
            Some(Picture::Still(img)) => Some(img),
            Some(Picture::Animated(frames)) => {
                let anim = self
                    .anims
                    .entry((serial.to_owned(), lead))
                    .or_insert_with(|| Anim { frame: 0, due: Instant::now() + frames[0].1 });
                Some(&frames[anim.frame % frames.len()].0)
            }
            None => None,
        };
        let source = face.widget.as_ref().and_then(|w| self.sources.card(&w.widget, &self.config.status));
        let live = source.as_ref().map(|(card, _)| card).or_else(|| face.widget.as_ref().and_then(|w| self.live.get(&w.widget)));
        let images: Vec<(u8, anyhow::Result<Vec<u8>>)> = match &merged {
            Some(m) => {
                let whole = self.renderer.render_merged(&face, m.span, frame, live, turn);
                m.cells.iter().map(|&(hw, col, row)| (hw, render::encode(&render::tile(&whole, col, row)))).collect()
            }
            None => vec![(target, self.renderer.render(&face, size, frame, live, turn))],
        };
        let binding = source.and_then(|(_, binding)| binding);
        for (target, jpeg) in images {
            match jpeg {
                Ok(j) => self.show_inner(serial, target, Arc::new(j), false, None, binding.clone()),
                Err(e) => log::error!("rendering: {e:#}"),
            }
        }
    }

    /// Send an image to a display target if it changed. `throttle`: claimed frames, whose
    /// `display` events are rate-limited (see [`Controller::flush_displays`]).
    fn show(&mut self, serial: &str, target: u8, jpeg: Arc<Vec<u8>>, throttle: bool) {
        self.show_bound(serial, target, jpeg, throttle, None);
    }

    fn show_bound(&mut self, serial: &str, target: u8, jpeg: Arc<Vec<u8>>, throttle: bool, binding: Option<String>) {
        self.show_inner(serial, target, jpeg, throttle, binding, None);
    }

    fn show_inner(&mut self, serial: &str, target: u8, jpeg: Arc<Vec<u8>>, throttle: bool,
                  binding: Option<String>, source: Option<masterhub_sessions::Binding>) {
        let Some(m) = self.modules.get_mut(serial) else { return };
        if m.shown.get(&target).is_some_and(|old| *old == jpeg)
            && m.bindings.get(&target).map(|(id, _)| id) == binding.as_ref()
            && m.source_displays.get(&target).and_then(|d| d.binding()) == source.as_ref()
        {
            return;
        }
        m.bindings.remove(&target);
        let written = binding.map(|id| {
            let done = Arc::new(std::sync::OnceLock::new());
            m.bindings.insert(target, (id, done.clone()));
            done
        });
        m.shown.insert(target, jpeg.clone());
        let it = if target == TARGET_DIAL { ImageTarget::Dial } else { ImageTarget::Key(target) };
        m.source_displays.remove(&target);
        let written = written.or_else(|| source.map(|b| m.source_displays.entry(target).or_default().begin(b)));
        let _ = m.tx.send(DeviceCmd::Image { target: it, jpeg: jpeg.clone(), written });
        let key = (serial.to_owned(), target);
        self.snapshot.lock().unwrap().displays.insert(key.clone(), jpeg.clone());
        if throttle && self.display_sent.get(&key).is_some_and(|t| t.elapsed() < DISPLAY_EVERY) {
            self.display_pending.insert(key, jpeg);
            return;
        }
        self.display_pending.remove(&key);
        self.display_sent.insert(key, Instant::now());
        self.events.send(Event::Display(DisplayImage::new(serial, target, &jpeg)));
    }

    /// How far to turn a module's images (clockwise) so they read upright for the user: the
    /// inverse of the module's rotation on the Base plus the Base's rotation on the desk.
    fn turn_for(&self, serial: &str) -> u16 {
        if !self.config.upright {
            return 0;
        }
        let m = self.modules.get(serial);
        let module = m.and_then(|m| m.placement).map_or(0, |p| p.rotation);
        layout::upright_turn(module, self.base_rotation(m.and_then(|m| m.base.as_deref())))
    }

    fn advance_animations(&mut self, now: Instant) {
        let due: Vec<(String, u8)> = self.anims.iter().filter(|(_, a)| a.due <= now).map(|(k, _)| k.clone()).collect();
        for (serial, target) in due {
            let merged = self.merged_at(&serial, target);
            if merged.as_ref().is_some_and(|m| m.cells[0].0 != target) {
                // Another of the merged key's screens keeps its animation now.
                self.anims.remove(&(serial, target));
                continue;
            }
            let size = match &merged {
                Some(m) => render::merged_px(m.span, self.turn_for(&serial)),
                None if target == TARGET_DIAL => (DIAL_SIZE, DIAL_SIZE),
                None => (KEY_SIZE, KEY_SIZE),
            };
            let delay = self
                .face_for(&serial, target)
                .and_then(|f| Some((f.image?, f.fit.unwrap_or_default())))
                .and_then(|(p, fit)| self.picture(&p, size, fit))
                .and_then(|pic| match &*pic {
                    Picture::Animated(frames) => {
                        let anim = self.anims.get_mut(&(serial.clone(), target))?;
                        anim.frame = (anim.frame + 1) % frames.len();
                        Some(frames[anim.frame].1)
                    }
                    Picture::Still(_) => None,
                });
            match delay {
                Some(d) => {
                    if let Some(a) = self.anims.get_mut(&(serial.clone(), target)) {
                        // Catch up without drifting, but don't spin after a long stall.
                        a.due = (a.due + d).max(now);
                    }
                    self.refresh_target(&serial, target);
                }
                None => {
                    self.anims.remove(&(serial, target));
                }
            }
        }
    }

    /// Sample live data for widgets visible on connected displays.
    fn sample_widgets(&mut self) {
        let needed = self.visible_widgets();
        // Widgets with a `refresh` of more than a tick keep their value in between.
        let refresh = self.widget_refresh();
        let now = Instant::now();
        let due = |w: &Widget, sampled: &HashMap<Widget, Instant>| match refresh.get(w) {
            Some(&secs) if secs > 1 => sampled
                .get(w)
                .is_none_or(|t| now.duration_since(*t) + Duration::from_millis(200) >= Duration::from_secs(u64::from(secs))),
            _ => true,
        };
        let fresh: Vec<Widget> = needed.iter().filter(|w| due(w, &self.sampled)).cloned().collect();
        let mut live = self.stats.sample(&fresh);
        for w in &needed {
            if !fresh.contains(w)
                && let Some(v) = self.live.get(w)
            {
                live.insert(w.clone(), v.clone());
            }
        }
        for w in fresh {
            self.sampled.insert(w, now);
        }
        self.sampled.retain(|w, _| needed.contains(w));
        self.live = live;
        let slots = self.session_slots();
        for w in &needed {
            self.set_timer_live(w, now);
        }
        self.schedule_timers(&needed, now);
        for w in needed {
            self.set_session_live(w, slots);
        }
    }

    /// The shortest `refresh` of each visible widget that has one.
    fn widget_refresh(&self) -> HashMap<Widget, u16> {
        let mut out: HashMap<Widget, u16> = HashMap::new();
        let mut targets: Vec<(&str, u8)> = Vec::new();
        for (s, m) in &self.modules {
            match m.info.kind {
                ModuleKind::Keypad => targets.extend((0..KEY_COUNT as u8).map(|t| (s.as_str(), t))),
                ModuleKind::Dial => targets.push((s, TARGET_DIAL)),
                _ => {}
            }
        }
        for (s, t) in targets {
            if let Some(w) = self.face_for(s, t).and_then(|f| f.widget)
                && let Some(r) = w.refresh
            {
                let e = out.entry(w.widget).or_insert(r);
                *e = (*e).min(r);
            }
        }
        out
    }

    /// Widgets on the connected displays right now.
    fn visible_widgets(&self) -> Vec<Widget> {
        let mut needed = Vec::new();
        for (s, m) in &self.modules {
            let targets: Vec<u8> = match m.info.kind {
                ModuleKind::Keypad => (0..KEY_COUNT as u8).collect(),
                ModuleKind::Dial => vec![TARGET_DIAL],
                _ => continue,
            };
            for t in targets {
                if self.claims.owner(Control::of_target(if t == TARGET_DIAL { t } else { self.key_of(s, t) })).is_some() {
                    continue;
                }
                if let Some(w) = self.face_for(s, t).and_then(|f| f.widget) {
                    needed.push(w.widget);
                }
            }
        }
        needed
    }

    // ───────────────────────────── input ─────────────────────────────

    fn input(&mut self, serial: &str, report: InputReport, at: Instant) {
        let mut events: Vec<(&'static str, u8, &'static str, Option<u8>)> = Vec::new();
        let Some(m) = self.modules.get_mut(serial) else { return };
        let initial = matches!(report, InputReport::Faders(_)) && m.faders.is_none();
        match report {
            InputReport::Keys(state) => {
                let turn = m.key_turn;
                for (i, down) in m.keys.update(state) {
                    events.push(("key", layout::key_index(i as u8, turn), if down { "down" } else { "up" }, None));
                }
            }
            InputReport::Faders(pos) => {
                let prev = m.faders.replace(pos);
                for i in 0..5 {
                    if prev.is_none_or(|p| p[i] != pos[i]) {
                        events.push(("fader", i as u8, "move", Some(pos[i])));
                    }
                }
            }
            InputReport::Rollers { left, right } => {
                for (idx, roll) in [(0, left), (1, right)] {
                    if let Some(r) = roll {
                        events.push(("roller", idx, if r == Roll::Away { "away" } else { "toward" }, None));
                    }
                }
            }
            InputReport::KnobTurn(turns) => {
                for (i, rot) in turns.into_iter().enumerate() {
                    if let Some(r) = rot {
                        events.push(("knob", i as u8, if r == Rotation::Clockwise { "cw" } else { "ccw" }, None));
                    }
                }
            }
            InputReport::KnobButtons(state) => {
                for (i, down) in m.knob_buttons.update(state) {
                    events.push(("knob", i as u8, if down { "down" } else { "up" }, None));
                }
            }
            InputReport::DialTurn(r) => events.push(("dial", 0, if r == Rotation::Clockwise { "cw" } else { "ccw" }, None)),
            InputReport::DialButton { pressed } => events.push(("dial", 0, if pressed { "down" } else { "up" }, None)),
            InputReport::BaseOrientation { horizontal } => {
                let Some(horizontal) = self.tilt.entry(serial.to_owned()).or_default().reading(horizontal, Instant::now())
                else {
                    return;
                };
                if self.sensor_horizontal.get(serial) != Some(&horizontal) {
                    log::info!("Base tilt sensor: {}", if horizontal { "landscape" } else { "portrait" });
                    self.sensor_horizontal.insert(serial.to_owned(), horizontal);
                    self.publish_modules();
                    // Turn the screens to the new orientation.
                    self.refresh_all();
                    self.publish_claims();
                }
            }
            InputReport::Unknown { .. } => {}
        }

        for (control, index, event, value) in events {
            log::debug!("{control} {index} {event} {value:?}");
            let Some(target) = Control::of_input(control, index) else { continue };
            if self.consume_wake(serial, target, event, at, initial) {
                continue;
            }
            let claim = self.claims.owner(target);
            let ctl = if control == "dial" { TARGET_DIAL } else { index };
            if matches!(control, "key" | "dial") {
                let hw = if ctl == TARGET_DIAL { ctl } else { self.key_of(serial, ctl) };
                let module = self.modules.get_mut(serial).unwrap();
                if event == "up" && module.question_down.remove(&hw) {
                    continue;
                }
                if event == "down" && let Some(id) = claim.and_then(|owner| self.question_binding(owner)) {
                    // Even a press rejected during transfer owns its matching release.
                    self.modules.get_mut(serial).unwrap().question_down.insert(hw);
                    if !self.binding_ready(serial, ctl, &id, at) {
                        continue;
                    }
                }
            }
            let msg = InputMsg {
                serial: serial.to_owned(),
                control: control.into(),
                index,
                event: event.into(),
                value,
                claim,
            };
            self.events.send(Event::Input(msg));
            if claim.is_some() || self.paused {
                continue;
            }
            if self.source_input(serial, control, index, event, at) {
                continue;
            }
            if control == "dial" && self.dial_input(serial, event) {
                continue;
            }
            if control == "key" && self.key_input(serial, index, event) {
                continue;
            }
            if let Some(action) = self.binding(serial, control, index, event) {
                let coalesce = (control == "fader").then(|| format!("{serial}/fader{index}"));
                self.run_bound(serial, action, value, coalesce);
            }
        }
    }

    /// How long a key or the dial is held before `long_press` runs.
    fn long_press(&self) -> Duration {
        Duration::from_millis(self.config.long_press_ms.unwrap_or(LONG_PRESS_MS))
    }

    /// Keys with a `long_press`; whether this took the event.
    fn key_input(&mut self, serial: &str, index: u8, event: &str) -> bool {
        let held = self.key_holds.iter().position(|h| h.serial == serial && h.index == index);
        let held = held.map(|i| self.key_holds.remove(i));
        match event {
            "down" => {
                let Some(k) = self.key_ref(serial, index) else { return false };
                let Some(long) = k.long_press.clone() else { return false };
                let (press, release) = (k.press.clone(), k.release.clone());
                let serial = serial.to_owned();
                self.key_holds.push(KeyHold { serial, index, since: self.gesture_time(), fired: false, press, release, long });
                true
            }
            "up" => {
                let Some(h) = held else { return false };
                if !h.fired {
                    for action in [h.press, h.release].into_iter().flatten() {
                        self.run_bound(serial, action, None, None);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Run the long press of every key held long enough.
    fn advance_key_holds(&mut self, now: Instant, long: Duration) {
        let claims = &self.claims;
        self.key_holds.retain(|h| claims.owner(Control::Key(h.index)).is_none());
        let mut due = Vec::new();
        for h in self.key_holds.iter_mut().filter(|h| !h.fired && now >= h.since + long) {
            h.fired = true;
            due.push((h.serial.clone(), h.long.clone()));
        }
        for (serial, action) in due {
            self.run_bound(&serial, action, None, None);
        }
    }

    /// Keys still down run nothing more: their bindings are stale.
    fn call_off_key_holds(&mut self) {
        self.key_holds.iter_mut().for_each(|h| h.fired = true);
    }

    /// Run the action bound to a control of module `serial`: paging stays on a keypad with pages
    /// of its own.
    fn run_bound(&mut self, serial: &str, action: Action, value: Option<u8>, coalesce: Option<String>) {
        if !self.navigate_lane(serial, &action) {
            self.run_action(action, value, coalesce);
        }
    }

    /// The picker and `long_press` on the dial; whether they took the event.
    fn dial_input(&mut self, serial: &str, event: &str) -> bool {
        if event == "up" && std::mem::take(&mut self.swallow_dial_up) {
            return true;
        }
        if event == "down" {
            self.swallow_dial_up = false;
        }
        if self.picker.is_some() {
            return self.picker_input(event);
        }
        let has_long = self.dial_for(serial).is_some_and(|d| d.long_press.is_some());
        match event {
            "down" if has_long => {
                // Press waits for the release, to tell it from a long press.
                self.dial_hold = Some(DialHold { serial: serial.to_owned(), since: self.gesture_time(), fired: false });
                true
            }
            "up" => match self.dial_hold.take() {
                Some(h) if h.fired => true,
                Some(h) => {
                    for e in ["down", "up"] {
                        if let Some(a) = self.binding(&h.serial, "dial", 0, e) {
                            self.run_action(a, None, None);
                        }
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Resolve a volume or mute target; `app = "focused"` means the focused window's app.
    fn audio_target(&self, target: &AudioTarget) -> Option<crate::audio::Target> {
        match target {
            AudioTarget::App(a) if a.eq_ignore_ascii_case("focused") => {
                let class = self.active_app.clone().filter(|c| !c.is_empty())?;
                crate::audio::Target::resolve(&AudioTarget::App(class), &[])
            }
            t => crate::audio::Target::resolve(t, &self.config.audio_groups),
        }
    }

    /// Page, folder and `back` (in a folder) from a keypad with pages of its own move that
    /// keypad only; whether it took the action.
    fn navigate_lane(&mut self, serial: &str, action: &Action) -> bool {
        let Some(lane) = self.lane(serial).filter(|l| !l.pages.is_empty() || !l.folders.is_empty()) else { return false };
        let n = lane.pages.len().max(1);
        let named = match action {
            Action::Page(name) => lane.pages.iter().position(|x| x.name == *name),
            _ => None,
        };
        let (page, folders) = self.lane_pages.entry(serial.to_owned()).or_default();
        match action {
            Action::Page(which) => {
                *page = match which.as_str() {
                    "next" => (*page + 1) % n,
                    "prev" => (*page + n - 1) % n,
                    _ => named.unwrap_or(*page),
                };
                folders.clear();
            }
            Action::Folder(name) => folders.push(name.clone()),
            Action::Back(_) if !folders.is_empty() => {
                folders.pop();
            }
            _ => return false,
        }
        self.anims.retain(|(s, _), _| s != serial);
        self.refresh_module(serial);
        self.publish_state();
        true
    }

    /// Run an action from a control or a `run_action` request.
    fn run_action(&mut self, action: Action, value: Option<u8>, coalesce: Option<String>) {
        match &action {
            Action::Session(slot) => self.bring_up(*slot),
            Action::Sessions(dir) => self.scroll_sessions(dir),
            Action::Timer(t) => self.run_timer(t, Instant::now()),
            _ if self.navigate(&action) => {}
            _ => {
                let audio = match &action {
                    Action::Volume(v) => self.audio_target(&v.target),
                    Action::Mute(m) => self.audio_target(&m.target),
                    _ => None,
                };
                let _ = self.actions.send(Request { action, value, coalesce, audio });
            }
        }
    }

    /// The action bound to an input of module `serial` in the active profile.
    fn question_binding(&self, owner: u64) -> Option<String> {
        let claim = self.claims.get(owner)?;
        crate::mcp::ask::is_question(&claim.name, claim.program.as_deref()).then(|| format!("question/{owner}"))
    }

    fn binding_ready(&self, serial: &str, ctl: u8, id: &str, at: Instant) -> bool {
        let hw = if ctl == TARGET_DIAL { ctl } else { self.key_of(serial, ctl) };
        // Compare the worker's input timestamp, even if the controller was busy
        // rendering for long enough that a queued press looks fresh at dispatch.
        let ready = |module: &Module, target| !module.needs_replug && module.bindings.get(&target).is_some_and(|(shown, written)| {
            shown == id && written.get().is_some_and(|time| at.saturating_duration_since(*time) >= Duration::from_millis(180))
        });
        ready(&self.modules[serial], hw) && (ctl == TARGET_DIAL || self.modules.values()
            .any(|m| m.info.kind == ModuleKind::Dial && ready(m, TARGET_DIAL)))
    }

    fn binding(&self, serial: &str, control: &str, index: u8, event: &str) -> Option<Action> {
        let p = self.profile_name()?;
        let lane = self.lane(serial);
        let pick = |cw: &Option<Action>, ccw: &Option<Action>, press: &Option<Action>, release: &Option<Action>| {
            match event {
                "cw" => cw.clone(),
                "ccw" => ccw.clone(),
                "down" => press.clone(),
                "up" => release.clone(),
                _ => None,
            }
        };
        match control {
            "key" => {
                let k = self.key_ref(serial, index)?;
                if event == "down" { k.press.clone() } else { k.release.clone() }
            }
            "fader" => match lane {
                Some(l) => l.faders.iter().find(|f| f.index == index)?.change.clone(),
                None => self.config.fader_of(p, index)?.change.clone(),
            },
            "knob" => {
                let k = match lane {
                    Some(l) => l.knobs.iter().find(|k| k.index == index)?,
                    None => self.config.knob_of(p, index)?,
                };
                pick(&k.cw, &k.ccw, &k.press, &k.release)
            }
            "dial" => {
                let d = self.dial_for(serial)?;
                pick(&d.cw, &d.ccw, &d.press, &d.release)
            }
            "roller" => {
                let side = if index == 0 { Side::Left } else { Side::Right };
                let roller = match lane {
                    Some(l) => l.rollers.iter().find(|r| r.side == side),
                    None => self.config.roller_of(p, side),
                };
                match roller {
                    Some(r) => if event == "away" { r.away.clone() } else { r.toward.clone() },
                    // Unbound, the left roller scrolls the session keys on screen.
                    None if side == Side::Left && self.session_slots() > 0 => {
                        Some(Action::Sessions(if event == "away" { "prev" } else { "next" }.into()))
                    }
                    None => None,
                }
            }
            _ => None,
        }
    }

    // ───────────────────────────── publishing ─────────────────────────────

    fn publish_state(&self) {
        let state = HubState {
            profile: self.profile_name().unwrap_or_default().to_owned(),
            page: self.page_ref().map(|p| p.name.clone()).or_else(|| self.folders.last().cloned()).unwrap_or_default(),
            in_folder: !self.folders.is_empty(),
            module_pages: self.modules.values().filter(|m| m.info.kind == ModuleKind::Keypad).filter_map(|m| {
                let serial = &m.info.serial;
                let lane = self.lane(serial)?;
                let (page, in_folder) = match self.lane_view(serial) {
                    PageView::Page(i) => (lane.pages.get(i).map(|p| p.name.clone()).unwrap_or_default(), false),
                    PageView::Folder(name) => (name.to_owned(), true),
                };
                Some((serial.clone(), ModulePage { page, in_folder }))
            }).collect(),
            horizontal: self.base_rotation(None) % 180 == 90,
            rotation: self.base_rotation(None),
            active_app: self.active_app.clone(),
            setup: Some(self.active_setup().name),
            reason: self.reason.clone(),
            pinned: self.engine.pin_state(&self.config),
            paused: self.paused,
        };
        let changed = {
            let mut s = self.snapshot.lock().unwrap();
            let changed = s.state != state;
            s.state = state.clone();
            changed
        };
        if changed {
            self.events.send(Event::State(state));
        }
    }

    fn publish_modules(&mut self) {
        let bases: Vec<(String, Option<String>, Vec<u8>)> =
            self.bases().filter_map(|b| Some((b.info.serial.clone(), b.info.usb_bus.clone(), b.info.usb_ports.clone()?))).collect();
        let mut modules: Vec<ModuleState> = self
            .modules
            .values()
            .map(|m| {
                let base = m.info.usb_ports.as_deref().and_then(|ports| base_of(m.info.usb_bus.as_deref(), ports, &bases));
                let socket = base.and_then(|b| layout::socket(m.info.usb_ports.as_deref()?, &bases[b].2));
                let placement = socket.as_deref().and_then(|s| layout::place(m.info.kind, s));
                let base = base.map(|b| bases[b].0.clone());
                ModuleState {
                    kind: m.info.kind.name().to_owned(),
                    serial: m.info.serial.clone(),
                    rotation: (m.info.kind == ModuleKind::Base).then(|| self.base_rotation(Some(&m.info.serial))),
                    key_turn: None,
                    base,
                    socket,
                    placement,
                    firmware: m.firmware.clone(),
                    needs_replug: m.needs_replug,
                    firmware_update: m.info.kind.firmware_update(m.firmware.as_deref()).map(str::to_owned),
                }
            })
            .collect();
        // Bases in USB order, each followed by its modules; modules on no known Base last.
        let order = |ms: &ModuleState| {
            let b = ms.base.as_ref().and_then(|s| bases.iter().position(|(serial, ..)| serial == s)).unwrap_or(usize::MAX);
            (b, ms.kind != "base")
        };
        modules.sort_by_key(order);
        // Keypads facing the other way from the first one number their keys from the far corner.
        let turn = |ms: &ModuleState| Some(layout::upright_turn(ms.placement?.rotation, self.base_rotation(ms.base.as_deref())));
        let first = modules.iter().filter(|ms| ms.kind == "keypad").find_map(turn);
        for ms in modules.iter_mut().filter(|ms| ms.kind == "keypad") {
            ms.key_turn = turn(ms).zip(first).map(|(t, f)| layout::key_turn(t, f)).filter(|&t| t != 0);
        }
        let mut moved = false;
        for ms in &modules {
            let key_turn = ms.key_turn.unwrap_or(0);
            if let Some(m) = self.modules.get_mut(&ms.serial)
                && (m.placement != ms.placement || m.base != ms.base || m.key_turn != key_turn)
            {
                m.placement = ms.placement;
                m.base = ms.base.clone();
                m.key_turn = key_turn;
                moved = true;
            }
        }
        self.snapshot.lock().unwrap().modules = modules.clone();
        self.publish_state();
        self.events.send(Event::Modules(modules));
        if moved {
            self.refresh_all();
        }
        self.publish_claims();
    }
}

/// Which of `bases` (serial, USB bus, USB ports) a module at `bus`/`ports` sits on: the one whose
/// top hub is above it, the deepest when several are (a Base behind another hub).
fn base_of(bus: Option<&str>, ports: &[u8], bases: &[(String, Option<String>, Vec<u8>)]) -> Option<usize> {
    bases
        .iter()
        .enumerate()
        .filter(|(_, (_, b_bus, b_ports))| b_bus.as_deref() == bus && layout::socket(ports, b_ports).is_some())
        .max_by_key(|(_, (_, _, b_ports))| b_ports.len())
        .map(|(i, _)| i)
}

#[cfg(target_os = "linux")]
pub fn process_alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(windows)]
pub fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        ok && code == STILL_ACTIVE as u32
    }
}

/// `kill(pid, 0)` succeeds, or fails only for lack of permission.
#[cfg(target_os = "macos")]
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: signal 0 sends nothing; it only checks that the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
pub fn process_alive(_pid: u32) -> bool {
    true
}

/// Where `back` outside a folder goes from profile `current`: the previous profile, else the
/// focused app's, else the default; never the current one.
fn led_mode_of(e: LedEffect) -> LedMode {
    match e {
        LedEffect::Off => LedMode::Off,
        LedEffect::Static => LedMode::Static,
        LedEffect::Breathing => LedMode::Breathing,
        LedEffect::Strobe => LedMode::Strobe,
        LedEffect::Spring => LedMode::Spring,
        LedEffect::Cycling => LedMode::Cycling,
        LedEffect::Random => LedMode::Random,
        LedEffect::Wave => LedMode::Wave,
        LedEffect::Water => LedMode::Water,
        LedEffect::Rainbow => LedMode::Rainbow,
    }
}

fn back_target(current: usize, previous: Option<usize>, app: usize, profiles: usize) -> Option<usize> {
    [previous, Some(app), Some(0)].into_iter().flatten().find(|&i| i != current && i < profiles)
}

impl Reporter {
    /// A new source; `seq` is `Controller::reports`.
    fn new(status: Status, pid: Option<u32>, file: Option<SessionFile>, seq: &mut u64) -> Self {
        let r = Self {
            status,
            pid,
            first: *seq,
            changed: *seq,
            changed_at: now_ms(),
            view: None,
            pressed: 0,
            waiting: false,
            file,
            discovered: false,
            remote: false,
            reported: Instant::now(),
            detail: Default::default(),
            note: None,
        };
        *seq += 1;
        r
    }

    /// Set the status; whether it changed. `seq` stamps the change (`Controller::reports`).
    /// Ready ends the turn on every path (hook, session file, timeout), and with it what the
    /// agent said it was doing.
    fn set(&mut self, status: Status, seq: &mut u64) -> bool {
        let cleared = status == Status::Ready && self.note.take().is_some();
        if self.status == status {
            return cleared;
        }
        self.status = status;
        self.changed = *seq;
        self.changed_at = now_ms();
        *seq += 1;
        true
    }

    /// Ready, and you have looked at it since its turn ended: in the desktop app, or by
    /// bringing it up from its key.
    fn checked(&self) -> bool {
        if self.status != Status::Ready {
            return false;
        }
        let ended = self.view.and_then(|v| v.turn_ended).unwrap_or(self.changed_at);
        self.view.map_or(0, |v| v.focused).max(self.pressed) >= ended
    }

    /// Group in the `urgent` order: waiting for you, finished and not checked yet, working,
    /// finished and checked.
    fn urgency(&self) -> u8 {
        match self.status {
            Status::Attention => 0,
            Status::Ready if !self.checked() => 1,
            Status::Working => 2,
            Status::Ready => 3,
        }
    }

    /// Start order: when Claude Code started it, then when it first reported.
    fn started(&self) -> (u64, u64) {
        (self.file.as_ref().and_then(|f| f.started_at).unwrap_or(u64::MAX), self.first)
    }
}

/// Put sessions in slot order. `started` keeps keys in place as sessions come and go; the
/// others put recent changes, or sessions waiting for you, first.
fn sort_sessions(v: &mut [&Reporter], sort: SessionSort) {
    match sort {
        SessionSort::Started => v.sort_by_key(|r| r.started()),
        SessionSort::Changed => v.sort_by_key(|r| (Reverse(r.changed), r.started())),
        // `Status` is ordered by urgency.
        SessionSort::Urgent => v.sort_by_key(|r| (r.urgency(), Reverse(r.changed), r.started())),
    }
}

/// The first session on the page that holds `offset`, with `slots` keys a page; on the last
/// page when sessions have gone since.
fn page_start(offset: usize, total: usize, slots: usize) -> usize {
    if slots == 0 {
        return 0;
    }
    (offset / slots * slots).min(total.saturating_sub(1) / slots * slots)
}

/// What a session's status becomes when its file starts or stops waiting for the user (`was`,
/// `now`), `None` to keep it: attention while it waits, then what the file says, unless a hook
/// has changed the status in between.
fn file_wait(status: Status, was: bool, now: bool, file: Option<Status>) -> Option<Status> {
    match (was, now) {
        (false, true) if status != Status::Attention => Some(Status::Attention),
        (true, false) if status == Status::Attention => file.filter(|s| *s != Status::Attention),
        _ => None,
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn mtime(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The status a report leaves: one from background work (a subagent's tool call) says the
/// source is not done yet, so it turns `ready` into `working`, but never hides `attention`.
fn reported_status(old: Option<Status>, new: Status, background: bool) -> Status {
    match old {
        Some(Status::Attention) if background => Status::Attention,
        _ => new,
    }
}

/// Whether a `working` session has waited too long on background work: its process is idle
/// and nothing has reported since. Catches a wake-up that never came (agents stopped by hand,
/// a lost hook event).
fn waited_too_long(status: Status, idle: bool, silent: Duration) -> bool {
    status == Status::Working && idle && silent >= BACKGROUND_TIMEOUT
}

/// The Base's tilt sensor, measured on hardware: while the Base sits at a stand's angle it
/// repeats its orientation every ~0.5 s (`1` landscape, `0` portrait); lying flat or standing
/// upright it goes quiet. While it is being moved it can send a reading or two that match
/// neither the old position nor the new one, and the last of them may be all there is once it
/// lies flat. A reading counts only once it has come [`TILT_REPEATS`] times in a row, each
/// within [`TILT_GAP`] of the one before, which the steady stream on a stand does within ~1.5 s.
/// The gap keeps stray readings from separate moves, with silence between them, from adding up.
#[derive(Debug, Default)]
struct TiltFilter {
    last: Option<(bool, Instant)>,
    count: u8,
}

const TILT_REPEATS: u8 = 3;
/// Twice the stream's ~0.5 s interval.
const TILT_GAP: Duration = Duration::from_secs(1);

impl TiltFilter {
    /// The orientation once `horizontal` has repeated enough, else `None`.
    fn reading(&mut self, horizontal: bool, now: Instant) -> Option<bool> {
        let streaming = self.last.is_some_and(|(h, at)| h == horizontal && now.saturating_duration_since(at) <= TILT_GAP);
        self.count = if streaming { self.count.saturating_add(1) } else { 1 };
        self.last = Some((horizontal, now));
        (self.count >= TILT_REPEATS).then_some(horizontal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faders_with_lights_of_their_own() {
        let mut c = controller(
            r##"
[[profile]]
name = "A"
[profile.leds]
fader = "#0000ff"
[[profile.module]]
serial = "F2"
leds = { fader = "#ff0000" }
"##,
        );
        let mut rxs = HashMap::new();
        for serial in ["F1", "F2"] {
            let info = ModuleInfo { kind: ModuleKind::Fader, serial: serial.into(), path: String::new(), usb_bus: None, usb_ports: None };
            let (tx, rx) = std::sync::mpsc::channel();
            c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
            rxs.insert(serial, rx);
        }
        let sent = |c: &Controller, s: &str| {
            while rxs[s].try_recv().is_ok() {}
            c.send_leds(s);
            match rxs[s].try_recv() {
                Ok(DeviceCmd::Output(r)) => r,
                _ => panic!("no LED reports for {s}"),
            }
        };
        let t = LedTarget::Index(0);
        let red = led_color(ModuleKind::Fader, t, Color::parse("#ff0000").unwrap().0).unwrap();
        let blue = led_color(ModuleKind::Fader, t, Color::parse("#0000ff").unwrap().0).unwrap();
        assert!(sent(&c, "F2").contains(&red));
        assert!(sent(&c, "F1").contains(&blue));
    }

    #[test]
    fn keypads_with_pages_of_their_own() {
        let mut c = controller(
            r#"
[[profile]]
name = "A"
[[profile.page]]
name = "Main"
[[profile.page.key]]
index = 0
label = "Shared"
[[profile.module]]
serial = "K2"
[[profile.module.page]]
name = "One"
[[profile.module.page.key]]
index = 0
label = "Own"
press = { page = "next" }
[[profile.module.page]]
name = "Two"
[[profile.module.page.key]]
index = 0
label = "Second"
press = { page = "One" }
"#,
        );
        for serial in ["K1", "K2"] {
            let info = ModuleInfo { kind: ModuleKind::Keypad, serial: serial.into(), path: String::new(), usb_bus: None, usb_ports: None };
            let (tx, _rx) = std::sync::mpsc::channel();
            c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
        }
        let label = |c: &Controller, s: &str| c.face_for(s, 0).and_then(|f| f.label);
        assert_eq!(label(&c, "K1").as_deref(), Some("Shared"));
        assert_eq!(label(&c, "K2").as_deref(), Some("Own"));
        // Paging the second keypad leaves the first, and the profile, where they were.
        let next = c.binding("K2", "key", 0, "down").unwrap();
        assert!(c.navigate_lane("K2", &next));
        assert_eq!(label(&c, "K2").as_deref(), Some("Second"));
        assert_eq!((label(&c, "K1").as_deref(), c.page), (Some("Shared"), 0));
        let one = c.binding("K2", "key", 0, "down").unwrap();
        assert!(c.navigate_lane("K2", &one));
        assert_eq!(label(&c, "K2").as_deref(), Some("Own"));
        // A keypad showing the profile's pages pages the profile.
        assert!(!c.navigate_lane("K1", &next));
        // Another profile starts every keypad on its first page.
        c.lane_pages.insert("K2".into(), (1, Vec::new()));
        c.switch_profile(0);
        assert_eq!(label(&c, "K2").as_deref(), Some("Own"));
    }

    const MERGED: &str = r##"
[[pinned]]
index = 7
label = "Pinned"
[[profile]]
name = "A"
[[profile.page]]
name = "P"
[[profile.page.key]]
index = 1
span = [2, 2]
image = "IMAGE"
fit = "fill"
press = { timer = "toggle" }
[[profile.page.key]]
index = 2
label = "Hidden"
"##;

    /// A 2×2 px picture with a colour per corner: red, green, blue, white.
    fn corners() -> (PathBuf, String) {
        let path = std::env::temp_dir().join(format!("omh-merged-{}-{:?}.gif", std::process::id(), std::thread::current().id()));
        let frame = |c: [[u8; 4]; 4]| {
            image::Frame::from_parts(image::RgbaImage::from_fn(20, 20, |x, y| image::Rgba(c[(x / 10 + y / 10 * 2) as usize])), 0, 0, image::Delay::from_numer_denom_ms(100, 1))
        };
        let (r, g, b, w) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255; 4]);
        let mut gif = image::codecs::gif::GifEncoder::new(std::fs::File::create(&path).unwrap());
        gif.encode_frames([frame([r, g, b, w]), frame([w, b, g, r])]).unwrap();
        drop(gif);
        let toml = MERGED.replace("IMAGE", &path.display().to_string().replace('\\', "/"));
        (path, toml)
    }

    fn keypad(c: &mut Controller, serial: &str, sysfs: &str) {
        let usb_ports = masterhub_core::layout::ports_from_sysfs(sysfs);
        let kind = if serial == "B" { ModuleKind::Base } else { ModuleKind::Keypad };
        let info = ModuleInfo { kind, serial: serial.into(), path: String::new(), usb_bus: Some("1".into()), usb_ports };
        let (tx, _rx) = std::sync::mpsc::channel();
        c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
    }

    /// The colour in the middle of a hardware key, as one letter.
    fn middle(c: &Controller, serial: &str, hw: u8) -> char {
        let img = image::load_from_memory(&c.modules[serial].shown[&hw]).unwrap().into_rgb8();
        match img.get_pixel(36, 36).0.map(|v| v > 128) {
            [true, false, false] => 'r',
            [false, true, false] => 'g',
            [false, false, true] => 'b',
            [true, true, true] => 'w',
            _ => '.',
        }
    }

    #[test]
    fn merged_keys_share_one_picture_and_one_action() {
        let (path, toml) = corners();
        let mut c = controller(&toml.replace("[[profile]]", "[[profile]]\napps = []"));
        keypad(&mut c, "K", "1-2.1.2.2");
        let shown = |c: &Controller| [1, 2, 6].map(|k| middle(c, "K", k));
        // Upright in whatever way the keypad lies, so compare as a set of colours.
        assert_eq!(shown(&c).into_iter().collect::<std::collections::BTreeSet<_>>().len(), 3);
        // The pinned key stays on top of the fourth one.
        assert_eq!(c.face_for("K", 7).unwrap().label.as_deref(), Some("Pinned"));
        for key in [1, 2, 6] {
            assert!(matches!(c.binding("K", "key", key, "down"), Some(Action::Timer(_))), "key {key}");
        }
        assert_eq!(c.binding("K", "key", 7, "down"), None);
        assert_eq!(c.binding("K", "key", 0, "down"), None);

        // One animation for all of it.
        assert_eq!(c.anims.keys().map(|(_, k)| *k).collect::<Vec<_>>(), [1]);
        let before = shown(&c);
        c.advance_animations(Instant::now() + Duration::from_secs(1));
        assert!(shown(&c).iter().zip(before).all(|(now, then)| *now != then));

        // A claim takes a single screen; the rest keeps the picture and the animation.
        let controls = Controls { keys: vec![1], ..Default::default() };
        c.handle(Msg::Claim { claim: 1, name: "x".into(), controls, apps: vec![], priority: 0, pid: None, program: None });
        c.refresh_all();
        assert_eq!(middle(&c, "K", 1), '.');
        assert_eq!(c.anims.keys().map(|(_, k)| *k).collect::<Vec<_>>(), [2]);
        c.handle(Msg::Release { claim: 1 });
        c.refresh_all();
        assert_ne!(middle(&c, "K", 1), '.');
        c.advance_animations(Instant::now() + Duration::from_secs(1));
        assert_eq!(c.anims.keys().map(|(_, k)| *k).collect::<Vec<_>>(), [1]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn merged_keys_read_upright_on_a_turned_keypad() {
        let (path, toml) = corners();
        // Landscape and portrait Base, keypads facing each other.
        for orientation in ["landscape", "portrait"] {
            let toml = format!("orientation = \"{orientation}\"\n{}", toml.replace("index = 7", "index = 14"));
            let mut c = controller(&toml);
            for (serial, sysfs) in [("B", "1-2.1.4.4"), ("K1", "1-2.1.2.2"), ("K2", "1-2.1.4.1")] {
                keypad(&mut c, serial, sysfs);
            }
            assert_eq!((c.modules["K1"].key_turn, c.modules["K2"].key_turn), (0, 180));
            for (serial, first) in [("K1", 1u8), ("K2", 7)] {
                // The four screens, clockwise from the hardware's top left...
                let mut seen = [first, first + 1, first + 6, first + 5].map(|k| middle(&c, serial, k));
                // ...and from the user's: the hardware is turned back by `turn_for`.
                seen.rotate_left(usize::from(c.turn_for(serial) / 90));
                assert_eq!(seen, ['r', 'g', 'w', 'b'], "{orientation} {serial}");
            }
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn state_tracks_connected_keypads_and_inherited_pages() {
        let mut c = controller(r#"
[[profile]]
name = "Live"
base = "Desktop"
[[profile.page]]
name = "Main"
[[profile.page]]
name = "Other"
[[profile]]
name = "Desktop"
[[profile.module]]
serial = "K2"
[[profile.module.page]]
name = "One"
[[profile.module.page]]
name = "Two"
[[profile.module.folder]]
name = "Tools"
[[profile.module]]
serial = "K3"
[[profile.module.page]]
name = "Music"
"#);
        let state = |c: &Controller| c.snapshot.lock().unwrap().state.clone();
        let page = |name: &str, in_folder| ModulePage { page: name.into(), in_folder };
        assert!(state(&c).module_pages.is_empty());
        for serial in ["K1", "K2", "K3"] {
            let info = ModuleInfo { kind: ModuleKind::Keypad, serial: serial.into(), path: String::new(), usb_bus: None, usb_ports: None };
            let (tx, _rx) = std::sync::mpsc::channel();
            c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
        }
        assert_eq!(state(&c).module_pages, BTreeMap::from([
            ("K2".into(), page("One", false)), ("K3".into(), page("Music", false)),
        ]));
        c.run_bound("K2", Action::Page("next".into()), None, None);
        assert_eq!(state(&c).module_pages["K2"], page("Two", false));
        c.run_bound("K2", Action::Folder("Tools".into()), None, None);
        let s = state(&c);
        assert_eq!(s.module_pages["K2"], page("Tools", true));
        assert_eq!(s.module_pages["K3"], page("Music", false));
        assert_eq!(s.page, "Main");
        assert!(!s.in_folder);
        c.run_bound("K1", Action::Page("next".into()), None, None);
        assert_eq!(state(&c).page, "Other");
        assert_eq!(state(&c).module_pages, s.module_pages);
        c.run_bound("K2", Action::Back(true), None, None);
        assert_eq!(state(&c).module_pages["K2"], page("Two", false));
        c.switch_profile(1);
        assert_eq!(state(&c).module_pages["K2"], page("One", false));
        c.handle(Msg::Disconnected { serial: "K2".into() });
        assert_eq!(state(&c).module_pages, BTreeMap::from([("K3".into(), page("Music", false))]));
    }

    #[test]
    fn keypads_facing_each_other_number_keys_alike() {
        use masterhub_core::layout::ports_from_sysfs;
        let mut c = controller("[[profile]]\nname = \"A\"\n[[profile.page]]\nname = \"P\"\n[[profile.page.key]]\nindex = 0\nlabel = \"First\"\n");
        // A Base with keypads in sockets 122 (as the Base) and 141 (turned 180°).
        for (kind, serial, sysfs) in [(ModuleKind::Base, "B", "1-2.1.4.4"), (ModuleKind::Keypad, "K1", "1-2.1.2.2"), (ModuleKind::Keypad, "K2", "1-2.1.4.1")] {
            let info = ModuleInfo { kind, serial: serial.into(), path: String::new(), usb_bus: Some("1".into()), usb_ports: ports_from_sysfs(sysfs) };
            let (tx, _rx) = std::sync::mpsc::channel();
            c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
        }
        assert_eq!((c.modules["K1"].key_turn, c.modules["K2"].key_turn), (0, 180));
        let label = |c: &Controller, s: &str, hw: u8| c.face_for(s, hw).and_then(|f| f.label);
        assert_eq!(label(&c, "K1", 0).as_deref(), Some("First"));
        assert_eq!(label(&c, "K2", 14).as_deref(), Some("First"));
        assert_eq!(label(&c, "K2", 0), None);
    }

    #[test]
    fn each_base_has_its_own_orientation() {
        use masterhub_core::layout::ports_from_sysfs;
        let mut c = controller("[[base]]\nserial = \"B\"\norientation = \"portrait\"\n[[profile]]\nname = \"A\"\n");
        for (serial, sysfs) in [("A", "1-2.1.4.4"), ("B", "1-3.1.4.4")] {
            let info = ModuleInfo { kind: ModuleKind::Base, serial: serial.into(), path: String::new(), usb_bus: Some("1".into()), usb_ports: ports_from_sysfs(sysfs) };
            let (tx, _rx) = std::sync::mpsc::channel();
            c.handle(Msg::Connected { info, firmware: None, commands: tx, needs_replug: false });
        }
        // A follows the global `auto` (landscape until its sensor reports), B is pinned.
        assert_eq!((c.base_rotation(Some("A")), c.base_rotation(Some("B"))), (90, 0));
        let tilt = |c: &mut Controller, serial: &str, horizontal: bool| {
            for _ in 0..TILT_REPEATS {
                c.handle(Msg::Input { serial: serial.into(), report: InputReport::BaseOrientation { horizontal }, at: Instant::now() });
            }
        };
        // Each Base's sensor turns only that Base, and not a pinned one.
        tilt(&mut c, "A", false);
        assert_eq!((c.base_rotation(Some("A")), c.base_rotation(Some("B"))), (0, 0));
        tilt(&mut c, "B", true);
        tilt(&mut c, "A", true);
        assert_eq!((c.base_rotation(Some("A")), c.base_rotation(Some("B"))), (90, 0));
    }

    #[test]
    fn modules_find_their_base() {
        use masterhub_core::layout::ports_from_sysfs;
        let p = |n: &str| ports_from_sysfs(n).unwrap();
        // Two Bases on root ports 2 and 3 of bus 1, a third on bus 3 at the same ports as the first.
        let bases = vec![
            ("A".to_owned(), Some("1".to_owned()), p("1-2.1.4.4")),
            ("B".to_owned(), Some("1".to_owned()), p("1-3.1.4.4")),
            ("C".to_owned(), Some("3".to_owned()), p("3-2.1.4.4")),
        ];
        let on = |bus: &str, ports: &str| base_of(Some(bus), &p(ports), &bases);
        assert_eq!(on("1", "1-2.2.3"), Some(0));
        assert_eq!(on("1", "1-2.1.4.4"), Some(0));
        assert_eq!(on("1", "1-3.4.1"), Some(1));
        assert_eq!(on("3", "3-2.1.1.3"), Some(2));
        assert_eq!(on("1", "1-4.1"), None);
        // A Base behind a hub on root port 2 is deeper than one directly on it.
        let nested = vec![("A".to_owned(), None, p("1-2.1.4.4")), ("B".to_owned(), None, p("1-2.1.1.1.4.4"))];
        assert_eq!(base_of(None, &p("1-2.1.1.1.2.3"), &nested), Some(1));
    }

    #[test]
    fn background_reports_never_hide_attention() {
        use Status::*;
        assert_eq!(reported_status(Some(Ready), Working, true), Working);
        assert_eq!(reported_status(None, Working, true), Working);
        assert_eq!(reported_status(Some(Attention), Working, true), Attention);
        assert_eq!(reported_status(Some(Attention), Working, false), Working);
        assert_eq!(reported_status(Some(Working), Ready, false), Ready);
    }

    #[test]
    fn stuck_background_work_times_out() {
        let long = BACKGROUND_TIMEOUT + Duration::from_secs(1);
        assert!(waited_too_long(Status::Working, true, long));
        assert!(!waited_too_long(Status::Working, true, Duration::from_secs(60)));
        // Busy in a long tool call of its own.
        assert!(!waited_too_long(Status::Working, false, long));
        assert!(!waited_too_long(Status::Attention, true, long));
        assert!(!waited_too_long(Status::Ready, true, long));
    }

    fn session(status: Status, started: u64, changed: u64) -> Reporter {
        let file = SessionFile { started_at: Some(started), ..Default::default() };
        let mut r = Reporter::new(status, None, Some(file), &mut 0);
        r.changed = changed;
        r
    }

    #[test]
    fn sorts_sessions() {
        use Status::*;
        let all = [session(Working, 1, 5), session(Attention, 2, 1), session(Ready, 3, 3), session(Attention, 4, 4)];
        let order = |sort| {
            let mut v: Vec<&Reporter> = all.iter().collect();
            sort_sessions(&mut v, sort);
            v.iter().map(|r| r.started().0).collect::<Vec<_>>()
        };
        assert_eq!(order(SessionSort::Started), [1, 2, 3, 4]);
        assert_eq!(order(SessionSort::Changed), [1, 4, 3, 2]);
        // Waiting for you first, the most recent first within a status.
        assert_eq!(order(SessionSort::Urgent), [4, 2, 3, 1]);
    }

    #[test]
    fn checked_sessions_go_last() {
        use Status::*;
        let at = |status, started, changed, view: Option<View>, pressed| {
            let mut r = session(status, started, changed);
            (r.changed_at, r.view, r.pressed) = (1000, view, pressed);
            r
        };
        let focused = |focused, turn_ended| Some(View { focused, turn_ended: Some(turn_ended) });
        let all = [
            at(Ready, 1, 9, focused(2000, 1500), 0), // looked at in the app after it finished
            at(Ready, 2, 8, focused(1200, 1500), 0), // finished after you last looked
            at(Working, 3, 7, None, 0),
            at(Ready, 4, 6, None, 1500),             // brought up from its key
            at(Ready, 5, 5, None, 0),                // terminal session, never brought up
            at(Attention, 6, 4, focused(9000, 1), 0), // waiting for you, whatever you saw
        ];
        let checked: Vec<bool> = all.iter().map(Reporter::checked).collect();
        assert_eq!(checked, [true, false, false, true, false, false]);
        let mut v: Vec<&Reporter> = all.iter().collect();
        sort_sessions(&mut v, SessionSort::Urgent);
        assert_eq!(v.iter().map(|r| r.started().0).collect::<Vec<_>>(), [6, 2, 5, 3, 1, 4]);
    }

    #[test]
    fn follows_waiting_session_files() {
        use Status::*;
        // A prompt no hook reported: attention.
        assert_eq!(file_wait(Ready, false, true, Some(Attention)), Some(Attention));
        // Still waiting, but a hook has since said otherwise (answered, file not rewritten yet).
        assert_eq!(file_wait(Working, true, true, Some(Attention)), None);
        assert_eq!(file_wait(Attention, false, true, Some(Attention)), None);
        // Answered, and no hook said so: what the file says now.
        assert_eq!(file_wait(Attention, true, false, Some(Working)), Some(Working));
        assert_eq!(file_wait(Attention, true, false, Some(Ready)), Some(Ready));
        // A hook already moved it on.
        assert_eq!(file_wait(Working, true, false, Some(Working)), None);
        // Attention from a hook, the file never waited: left alone.
        assert_eq!(file_wait(Attention, false, false, Some(Working)), None);
    }

    #[test]
    fn status_changes_are_stamped() {
        let mut r = session(Status::Working, 1, 0);
        let mut seq = 7;
        assert!(!r.set(Status::Working, &mut seq));
        assert_eq!((r.changed, seq), (0, 7));
        assert!(r.set(Status::Ready, &mut seq));
        assert_eq!((r.status, r.changed, seq), (Status::Ready, 7, 8));
    }

    #[test]
    fn agent_notes_last_until_the_turn_ends() {
        use masterhub_core::ipc::SessionNote;
        let mut c = controller("[[profile]]\nname = \"A\"\n");
        let status = |c: &mut Controller, s: Status| {
            c.handle(Msg::SetStatus { source: "claude:a".into(), status: Some(s), pid: None, background: false, detail: None })
        };
        let note = |c: &Controller| c.snapshot.lock().unwrap().sessions.first().and_then(|s| s.note.clone());
        // A note for a session the service does not know is dropped.
        c.handle(Msg::SetNote { source: "claude:a".into(), note: Some(SessionNote { text: "x".into(), ..Default::default() }) });
        assert!(c.statuses.is_empty());
        status(&mut c, Status::Working);
        let fixing = SessionNote { text: "Fixing the tilt test".into(), done: Some(1), total: Some(3) };
        c.handle(Msg::SetNote { source: "claude:a".into(), note: Some(fixing.clone()) });
        assert_eq!(note(&c), Some(fixing.clone()));
        // Tool calls and questions keep it; the end of the turn clears it.
        status(&mut c, Status::Working);
        status(&mut c, Status::Attention);
        assert_eq!(note(&c), Some(fixing));
        status(&mut c, Status::Ready);
        assert_eq!(note(&c), None);
        // A late note must also disappear on a repeated Ready event.
        let r = c.statuses.get_mut("claude:a").unwrap();
        r.note = Some(SessionNote::default());
        assert!(r.set(Status::Ready, &mut 0));
        assert!(!r.set(Status::Ready, &mut 0));
        assert!(r.note.is_none());
        // Ready without a hook (the session file went idle, or a timeout) ends the turn too.
        c.handle(Msg::SetNote { source: "claude:a".into(), note: Some(SessionNote { text: "x".into(), ..Default::default() }) });
        let r = c.statuses.get_mut("claude:a").unwrap();
        r.set(Status::Working, &mut 0);
        assert!(r.note.is_some());
        r.set(Status::Ready, &mut 0);
        assert!(r.note.is_none());
    }

    #[test]
    fn session_pages() {
        // 13 keys a page.
        assert_eq!(page_start(0, 30, 13), 0);
        assert_eq!(page_start(13, 30, 13), 13);
        assert_eq!(page_start(26, 30, 13), 26);
        // Past the end (sessions closed): the last page.
        assert_eq!(page_start(39, 30, 13), 26);
        assert_eq!(page_start(13, 13, 13), 0);
        assert_eq!(page_start(13, 0, 13), 0);
        // Fewer keys on this page than where the offset came from: the page that holds it.
        assert_eq!(page_start(13, 30, 5), 10);
        assert_eq!(page_start(5, 30, 0), 0);
    }

    // ───────── setups (no modules connected: nothing reaches hardware) ─────────

    pub(super) fn controller(toml: &str) -> Controller {
        let config = Config::parse(toml, std::path::Path::new(".")).unwrap();
        let (actions, _) = std::sync::mpsc::channel();
        let path = PathBuf::from("/nonexistent/openmasterhub/config.toml");
        Controller::new(config, toml.into(), path, actions, Arc::default(), Arc::default(), None)
    }

    fn live(c: &Controller) -> (String, Option<Reason>) {
        (c.profile_name().unwrap_or_default().to_owned(), c.reason.clone())
    }

    fn focus(c: &mut Controller, app: &str) {
        c.handle(Msg::ActiveApp(app.into()));
    }

    const LEGACY: &str = r#"
[[profile]]
name = "Default"
[[profile]]
name = "Streaming"
apps = ["obs", "com.obsproject.Studio"]
[[profile]]
name = "Shell"
apps = ["*ghostty"]
"#;

    #[test]
    fn legacy_config_behaves_as_before() {
        let mut c = controller(LEGACY);
        assert_eq!(live(&c), ("Default".into(), Some(Reason::Fallback)));
        for app in ["obs", "kitty", "com.mitchellh.ghostty", "OBS", "firefox"] {
            focus(&mut c, app);
            assert_eq!(c.profile, c.config.profile_for_app(app), "{app}");
        }
        // A profile chosen by hand stays until the focus changes, then the app's comes back.
        c.handle(Msg::SetProfile("Shell".into()));
        assert_eq!(live(&c), ("Shell".into(), Some(Reason::Manual)));
        focus(&mut c, GUI_APP_ID);
        assert_eq!(c.profile_name(), Some("Shell"));
        focus(&mut c, "firefox");
        assert_eq!(live(&c), ("Default".into(), Some(Reason::Fallback)));
        // A `profile` action too.
        c.run_action(Action::Profile("Streaming".into()), None, None);
        assert_eq!(live(&c), ("Streaming".into(), Some(Reason::Action)));
        // Back goes to the profile before.
        c.run_action(Action::Back(true), None, None);
        assert_eq!(c.profile_name(), Some("Default"));
        let state = c.snapshot.lock().unwrap().state.clone();
        assert_eq!((state.setup.as_deref(), state.pinned), (Some("Default"), None));
        // Only one setup: switching does nothing.
        c.run_action(Action::Setup("next".into()), None, None);
        assert_eq!(c.active_setup().name, "Default");
    }

    #[test]
    fn modes_switch_as_designed() {
        let mut c = controller(crate::setups::tests::FIXTURE);
        assert_eq!(live(&c), ("Desktop".into(), Some(Reason::Fallback)));
        focus(&mut c, "blender");
        assert_eq!(live(&c), ("Blender".into(), Some(Reason::Rule { pattern: "blender".into(), index: 0 })));

        // Manual: focus does nothing, next/prev step through the list (wrap on).
        c.handle(Msg::SetSetup("Stream".into()));
        assert_eq!(live(&c), ("Scenes".into(), Some(Reason::Manual)));
        focus(&mut c, "discord");
        assert_eq!(c.profile_name(), Some("Scenes"));
        c.run_action(Action::Profile("next".into()), None, None);
        assert_eq!(live(&c), ("Desktop".into(), Some(Reason::Manual)));
        assert_eq!(c.engine.manual.get("Stream").map(String::as_str), Some("Desktop"));
        c.run_action(Action::Profile("next".into()), None, None);
        assert_eq!(c.profile_name(), Some("Scenes"));
        c.run_action(Action::Profile("prev".into()), None, None);
        assert_eq!(c.profile_name(), Some("Desktop"));

        // Back to Work: the rules pick again; then Stream remembers its choice.
        c.handle(Msg::SetSetup("Work".into()));
        assert_eq!(c.profile_name(), Some("Desktop")); // discord is not in Work
        focus(&mut c, "godot");
        assert_eq!(c.profile_name(), Some("Godot"));
        c.handle(Msg::SetSetup("Stream".into()));
        assert_eq!(c.profile_name(), Some("Desktop"));

        // Hybrid: follows, a manual switch pins, the next app releases (release = next_app).
        c.run_action(Action::Setup("next".into()), None, None);
        assert_eq!(c.active_setup().name, "Play");
        focus(&mut c, "discord");
        assert_eq!(c.profile_name(), Some("Discord"));
        c.handle(Msg::SetProfile("Cyberpunk 2077".into()));
        assert_eq!(live(&c), ("Cyberpunk 2077".into(), Some(Reason::Pin)));
        assert_eq!(c.snapshot.lock().unwrap().state.pinned.as_ref().map(|p| p.profile.clone()).as_deref(), Some("Cyberpunk 2077"));
        focus(&mut c, "discord"); // the app it was pinned in: still pinned
        assert_eq!(c.profile_name(), Some("Cyberpunk 2077"));
        focus(&mut c, "kitty");
        assert_eq!(live(&c), ("Desktop light".into(), Some(Reason::Fallback)));
        assert!(c.snapshot.lock().unwrap().state.pinned.is_none());

        // The pin action toggles.
        c.run_action(Action::Pin(PinAction::Toggle), None, None);
        assert_eq!(live(&c), ("Desktop light".into(), Some(Reason::Pin)));
        c.run_action(Action::Pin(PinAction::Toggle), None, None);
        assert_eq!(live(&c), ("Desktop light".into(), Some(Reason::Fallback)));
        // Pinning outside hybrid setups does nothing.
        c.handle(Msg::SetSetup("Work".into()));
        c.handle(Msg::Pin(None));
        assert!(c.engine.pin.is_none());
    }

    #[test]
    fn pause_is_published_and_leaves_run_action_alone() {
        let mut c = controller(LEGACY);
        c.publish_state();
        assert!(!c.snapshot.lock().unwrap().state.paused);
        c.handle(Msg::Pause(true));
        assert!(c.paused && c.snapshot.lock().unwrap().state.paused);
        // Clients (tray, shortcuts, `ctl`) still switch while the controls are paused.
        c.handle(Msg::RunAction { action: Action::Profile("Shell".into()), value: None });
        assert_eq!(c.profile_name(), Some("Shell"));
        c.handle(Msg::Pause(false));
        assert!(!c.snapshot.lock().unwrap().state.paused);
    }

    #[test]
    fn pins_time_out_and_survive_focus() {
        let mut toml = crate::setups::tests::FIXTURE.replace(r#"release = "next_app""#, "release = \"timeout\"\nrelease_after = 1");
        toml.push('\n');
        let mut c = controller(&toml);
        c.handle(Msg::SetSetup("Play".into()));
        c.handle(Msg::Pin(Some("Discord".into())));
        focus(&mut c, "steam_app_1091500");
        assert_eq!(live(&c), ("Discord".into(), Some(Reason::Pin)));
        let at = c.engine.pin.as_ref().unwrap().at;
        c.check_pin_and_preview(at + Duration::from_secs(59));
        assert_eq!(c.profile_name(), Some("Discord"));
        c.check_pin_and_preview(at + Duration::from_secs(60));
        assert_eq!(live(&c), ("Cyberpunk 2077".into(), Some(Reason::Rule { pattern: "steam_app_1091500".into(), index: 0 })));
        // release_pin always ends it.
        c.handle(Msg::Pin(None));
        c.handle(Msg::ReleasePin);
        assert!(c.engine.pin.is_none());
    }

    #[test]
    fn key_long_press() {
        let toml = r#"
long_press_ms = 900
[[profile]]
name = "One"
[[profile.page]]
name = "Main"
[[profile.page.key]]
index = 0
press = { profile = "Two" }
long_press = { profile = "Three" }
[[profile.page.key]]
index = 1
long_press = { profile = "Three" }
[[profile.page.key]]
index = 2
press = { profile = "Two" }
[[profile]]
name = "Two"
[[profile]]
name = "Three"
"#;
        let mut c = controller(toml);
        // Tapped: nothing on the way down, the press on release.
        assert!(c.key_input("", 0, "down"));
        assert_eq!(c.profile_name(), Some("One"));
        assert!(c.key_input("", 0, "up"));
        assert_eq!(c.profile_name(), Some("Two"));

        // Held, with a second key down at the same time: each long press runs once, after
        // `long_press_ms`, and the releases do nothing.
        c.run_action(Action::Profile("One".into()), None, None);
        assert!(c.key_input("", 0, "down"));
        assert!(c.key_input("", 1, "down"));
        let since = c.key_holds[1].since;
        c.advance_timers(since + Duration::from_millis(LONG_PRESS_MS));
        assert_eq!(c.profile_name(), Some("One"));
        c.advance_timers(since + Duration::from_millis(900));
        assert_eq!(c.profile_name(), Some("Three"));
        assert!(c.key_holds.iter().all(|h| h.fired));
        assert!(c.key_input("", 0, "up"));
        assert!(c.key_input("", 1, "up"));
        assert_eq!(c.profile_name(), Some("Three"));
        assert!(c.key_holds.is_empty());

        // Paused while held: called off.
        c.run_action(Action::Profile("One".into()), None, None);
        assert!(c.key_input("", 0, "down"));
        c.call_off_key_holds();
        assert!(c.key_input("", 0, "up"));
        assert_eq!(c.profile_name(), Some("One"));

        // Without a long press a key is left to the usual bindings.
        assert!(!c.key_input("", 2, "down"));
        assert!(!c.key_input("", 2, "up"));
    }

    #[test]
    fn dial_long_press() {
        let toml = r#"
[[setup]]
name = "A"
profiles = []
fallback = "One"
[[setup]]
name = "B"
mode = "manual"
profiles = ["Two", "One"]
[[profile]]
name = "One"
dial = { press = { profile = "Two" }, long_press = { setup = "next" } }
[[profile]]
name = "Two"
dial = { press = { page = "next" } }
"#;
        let mut c = controller(toml);
        // Held: the long press, then the release does nothing.
        assert!(c.dial_input("", "down"));
        let since = c.dial_hold.as_ref().unwrap().since;
        c.advance_timers(since + Duration::from_millis(599));
        assert_eq!(c.active_setup().name, "A");
        c.advance_timers(since + Duration::from_millis(LONG_PRESS_MS));
        assert_eq!((c.active_setup().name.as_str(), c.profile_name()), ("B", Some("Two")));
        assert!(c.dial_input("", "up"));
        assert_eq!(c.profile_name(), Some("Two"));
        // Two has no long press: press and release go through as before.
        assert!(!c.dial_input("", "down"));
        assert!(!c.dial_input("", "up"));
        c.run_action(Action::Profile("next".into()), None, None);
        assert_eq!(c.profile_name(), Some("One"));
        // Tapped: the press runs on release.
        assert!(c.dial_input("", "down"));
        assert!(c.dial_input("", "up"));
        assert_eq!(c.profile_name(), Some("Two"));
        // `pick` without a dial connected steps to the next.
        c.run_action(Action::Setup("pick".into()), None, None);
        assert_eq!(c.active_setup().name, "A");
    }

    #[test]
    fn config_changes_keep_the_setup() {
        let mut c = controller(crate::setups::tests::FIXTURE);
        c.handle(Msg::SetSetup("Stream".into()));
        let renamed = crate::setups::tests::FIXTURE.replace(r#"name = "Stream""#, r#"name = "Live""#);
        let config = Config::parse(&renamed, std::path::Path::new(".")).unwrap();
        c.handle(Msg::ApplyConfig { config: Box::new(config), text: renamed });
        assert_eq!(c.active_setup().name, "Live");
        assert_eq!(live(&c), ("Scenes".into(), Some(Reason::Manual)));
        // The active setup removed: the first, deciding from the focused app.
        let gone = crate::setups::tests::FIXTURE.replace(r#"name = "Stream""#, r#"name = "Other""#).replace(r#"profiles = ["Scenes", "Desktop"]"#, r#"profiles = ["Desktop"]"#);
        let config = Config::parse(&gone, std::path::Path::new(".")).unwrap();
        focus(&mut c, "blender");
        c.handle(Msg::ApplyConfig { config: Box::new(config.clone()), text: gone.clone() });
        // Renamed again (same place, new name): followed.
        assert_eq!(c.active_setup().name, "Other");
        c.handle(Msg::SetSetup("Work".into()));
        let mut two = config;
        two.setups.remove(0);
        c.handle(Msg::ApplyConfig { config: Box::new(two), text: gone });
        assert_eq!(c.active_setup().name, "Other");
    }

    #[test]
    fn previews_go_back() {
        let mut c = controller(LEGACY);
        focus(&mut c, "obs");
        c.handle(Msg::Preview { name: "Shell".into(), secs: 10 });
        assert_eq!(live(&c), ("Shell".into(), Some(Reason::Action)));
        let until = c.preview.as_ref().unwrap().until;
        c.check_pin_and_preview(until);
        assert_eq!(live(&c), ("Streaming".into(), Some(Reason::Rule { pattern: "obs".into(), index: 0 })));
    }

    #[test]
    fn profile_named_like_a_keyword_is_targetable() {
        let toml = "[[profile]]\nname='Default'\n[[profile]]\nname='next'\n[[profile]]\nname='Other'\n";
        let mut c = controller(toml);
        c.run_action(Action::Profile("next".into()), None, None);
        assert_eq!(live(&c), ("next".into(), Some(Reason::Action)));
        // Without such a profile the keyword steps.
        let mut c = controller("[[profile]]\nname='Default'\n[[profile]]\nname='Other'\n");
        c.run_action(Action::Profile("next".into()), None, None);
        assert_eq!(c.profile_name(), Some("Other"));
    }

    #[test]
    fn back_matches_a_wildcard_with_nothing_focused() {
        let toml = "[[profile]]\nname='Default'\n[[profile]]\nname='Other'\napps=['foo']\n[[profile]]\nname='Any'\napps=['*']\n";
        let mut c = controller(toml);
        assert_eq!(c.profile_name(), Some("Default"));
        c.run_action(Action::Profile("Other".into()), None, None);
        c.previous_profile = None;
        // As with `profile_for_app("")`: an empty class matches `*`.
        c.run_action(Action::Back(true), None, None);
        assert_eq!(c.profile_name(), Some("Any"));
    }

    #[test]
    fn back_leaves_the_profile() {
        // Pinned Claude key pressed in Ghostty (1): back to Ghostty.
        assert_eq!(back_target(5, Some(1), 1, 6), Some(1));
        // Claude app focused (its profile 5 came from focus), Discord (2) before it.
        assert_eq!(back_target(5, Some(2), 5, 6), Some(2));
        // Nothing before: the default profile.
        assert_eq!(back_target(5, None, 5, 6), Some(0));
        // A previous profile that no longer exists is skipped.
        assert_eq!(back_target(5, Some(9), 5, 6), Some(0));
        assert_eq!(back_target(0, None, 0, 1), None);
    }

    #[test]
    fn question_owns_key_and_dial_releases_across_cancellation_and_replacement() {
        let mut hub = controller(r#"
[[profile]]
name="Desk"
dial={release={page="next"}}
[[profile.page]]
name="Main"
[[profile.page.key]]
index=2
release={page="next"}
[[profile.page]]
name="Other"
"#);
        let connect = |hub: &mut Controller, name: &str, kind| {
            let info = ModuleInfo { kind, serial: name.into(), path: String::new(), usb_bus: None, usb_ports: None };
            hub.handle(Msg::Connected { info, firmware: None, commands: std::sync::mpsc::channel().0, needs_replug: false });
        };
        connect(&mut hub, "keys", ModuleKind::Keypad);
        connect(&mut hub, "dial", ModuleKind::Dial);
        let claim = |hub: &mut Controller, claim| hub.handle(Msg::Claim {
            claim, name: "Agent question".into(), controls: Controls { keys: vec![2], dial: true, ..Default::default() },
            apps: vec![], priority: 100, pid: None, program: Some("OpenMasterHUB MCP".into()),
        });
        let start = Instant::now();
        let at = start + Duration::from_secs(1);
        let input = |hub: &mut Controller, pressed| {
            hub.input("keys", InputReport::Keys(std::array::from_fn(|i| pressed && i == 2)), at);
            hub.input("dial", InputReport::DialButton { pressed }, at);
        };
        claim(&mut hub, 17);
        for (serial, target) in [("keys", 2), ("dial", TARGET_DIAL)] {
            let jpeg = hub.modules[serial].shown[&target].clone();
            hub.handle(Msg::Frame { claim: 17, target, jpeg });
            hub.modules[serial].bindings[&target].1.set(start).unwrap();
        }
        input(&mut hub, true);
        hub.handle(Msg::Release { claim: 17 });
        input(&mut hub, false);
        assert_eq!(hub.page, 0);

        // Cancel before the frames arrive. Neither the successor nor the profile gets an up.
        claim(&mut hub, 18);
        input(&mut hub, true);
        hub.handle(Msg::Release { claim: 18 });
        claim(&mut hub, 19);
        hub.input("keys", InputReport::Keys([false; KEY_COUNT]), at);
        assert!(hub.modules["keys"].question_down.is_empty());
        hub.handle(Msg::Release { claim: 19 });
        hub.input("dial", InputReport::DialButton { pressed: false }, at);
        assert_eq!(hub.page, 0);

        claim(&mut hub, 20);
        input(&mut hub, true);
        hub.handle(Msg::Disconnected { serial: "keys".into() });
        hub.handle(Msg::Disconnected { serial: "dial".into() });
        hub.handle(Msg::Release { claim: 20 });
        connect(&mut hub, "keys", ModuleKind::Keypad);
        connect(&mut hub, "dial", ModuleKind::Dial);
        assert!(hub.modules["keys"].question_down.is_empty() && hub.modules["dial"].question_down.is_empty());
        hub.input("keys", InputReport::Keys(std::array::from_fn(|i| i == 2)), at);
        hub.input("keys", InputReport::Keys([false; KEY_COUNT]), at);
        assert_eq!(hub.page, 1);
    }

    #[test]
    fn question_waits_for_its_own_image_even_when_choices_match() {
        let mut hub = controller("[[profile]]\nname='Desk'\n[[profile.page]]\nname='Main'");
        let info = ModuleInfo { kind: ModuleKind::Keypad, serial: "keys".into(), path: String::new(), usb_bus: None, usb_ports: None };
        let (commands, _rx) = std::sync::mpsc::channel();
        hub.handle(Msg::Connected { info, firmware: None, commands, needs_replug: false });
        let info = ModuleInfo { kind: ModuleKind::Dial, serial: "dial".into(), path: String::new(), usb_bus: None, usb_ports: None };
        hub.handle(Msg::Connected { info, firmware: None, commands: std::sync::mpsc::channel().0, needs_replug: false });
        let pixels = hub.modules["keys"].shown[&2].clone();
        for claim in [17, 18] {
            hub.handle(Msg::Claim { claim, name: "Agent question".into(),
                controls: Controls { keys: vec![2], dial: true, ..Default::default() },
                apps: vec![], priority: 100, pid: None, program: Some("OpenMasterHUB MCP".into()) });
            let id = hub.question_binding(claim).unwrap();
            assert!(!hub.binding_ready("keys", 2, &id, Instant::now()));
            hub.handle(Msg::Frame { claim, target: 2, jpeg: pixels.clone() });
            hub.handle(Msg::Frame { claim, target: TARGET_DIAL, jpeg: pixels.clone() });
            let at = Instant::now();
            assert!(!hub.binding_ready("keys", 2, &id, at));
            hub.modules["keys"].bindings[&2].1.set(at).unwrap();
            assert!(!hub.binding_ready("keys", 2, &id, at));
            let later = at + Duration::from_secs(1);
            assert!(!hub.binding_ready("keys", 2, &id, later));
            hub.modules["dial"].bindings[&TARGET_DIAL].1.set(later).unwrap();
            assert!(!hub.binding_ready("keys", 2, &id, later));
            assert!(hub.binding_ready("keys", 2, &id, later + Duration::from_millis(180)));
            hub.handle(Msg::Release { claim });
            assert!(!hub.binding_ready("keys", 2, &id, at + Duration::from_secs(1)));
        }
    }

    #[test]
    fn conditions_switch_faces_and_leds() {
        let mut c = controller(
            r##"
[leds]
knob_mute_red = true
[[leds.rule]]
when = { command = "true" }
led = { knob = 0 }
color = "#00ff00"

[[profile]]
name = "A"
[[profile.page]]
name = "P"
[[profile.page.key]]
index = 0
label = "Mic"
when = { muted = { input = "default" } }
active = { label = "Muted", background = "#c62828" }
[[profile.knob]]
index = 0
cw = { volume = { level = "+2", app = "discord" } }
"##,
        );
        let mic = Condition::Muted(AudioTarget::Input);
        assert_eq!(c.face_for("", 0).unwrap().label.as_deref(), Some("Mic"));
        c.handle(Msg::Conditions(HashMap::from([(mic.clone(), true)])));
        let face = c.face_for("", 0).unwrap();
        assert_eq!((face.label.as_deref(), face.background), (Some("Muted"), Color::parse("#c62828")));

        c.watch_conditions();
        let watched: Vec<&Condition> = c.watched.iter().map(|(w, _)| w).collect();
        let discord = Condition::Muted(AudioTarget::App("discord".into()));
        let cmd = Condition::Command("true".into());
        assert_eq!(watched, vec![&mic, &discord, &cmd]);

        // knob_mute_red comes first, so a configured rule for the same ring wins.
        let rules = c.led_rules(&c.leds_for(""), "");
        let both = HashMap::from([(discord.clone(), true), (cmd, true)]);
        c.handle(Msg::Conditions(both));
        assert_eq!(c.active_rule(&rules, LedZone::Knob(0)).unwrap().color, Color::parse("#00ff00"));
        c.handle(Msg::Conditions(HashMap::from([(discord, true)])));
        assert_eq!(c.active_rule(&rules, LedZone::Knob(0)).unwrap().color, Color::parse("#ff0000"));
        assert!(c.active_rule(&rules, LedZone::Knob(1)).is_none());

        let mut leds = c.leds_for("");
        leds.knob_mute_color = Color::parse("#ff8080");
        let custom = c.led_rules(&leds, "");
        assert_eq!(c.active_rule(&custom, LedZone::Knob(0)).unwrap().color, leds.knob_mute_color);
        leds.knob_mute_red = Some(false);
        assert!(c.active_rule(&c.led_rules(&leds, ""), LedZone::Knob(0)).is_none());
    }

    #[test]
    fn tilt_ignores_passing_readings() {
        // Based on the recordings: landscape on the stand, then laid flat with one stray
        // portrait reading and silence, then portrait on the stand. Readings come every 0.5 s.
        let mut t = TiltFilter::default();
        let mut now = Instant::now();
        let mut feed = |t: &mut TiltFilter, rs: &[u8]| {
            rs.iter()
                .filter_map(|&r| {
                    now += Duration::from_millis(500);
                    t.reading(r == 1, now)
                })
                .last()
        };
        assert_eq!(feed(&mut t, &[1, 1]), None);
        assert_eq!(feed(&mut t, &[1, 1, 1, 1]), Some(true));
        assert_eq!(feed(&mut t, &[0]), None);
        assert_eq!(feed(&mut t, &[0, 1, 1, 1]), Some(true), "two stray portrait readings, then landscape");
        assert_eq!(feed(&mut t, &[0, 0, 0, 0]), Some(false));
    }

    #[test]
    fn tilt_strays_from_separate_moves_do_not_add_up() {
        // Laid flat three times, each move leaving one stray portrait reading, then silence.
        let mut t = TiltFilter::default();
        let start = Instant::now();
        for (i, secs) in [0, 60, 120].into_iter().enumerate() {
            assert_eq!(t.reading(false, start + Duration::from_secs(secs)), None, "stray {i}");
        }
        // Two quick strays in one move, then a third a while later.
        assert_eq!(t.reading(false, start + Duration::from_millis(180_200)), None);
        assert_eq!(t.reading(false, start + Duration::from_secs(200)), None);
    }
}
