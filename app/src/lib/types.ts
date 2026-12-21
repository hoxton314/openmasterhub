// Mirrors of the Rust types in masterhub-core (serde JSON shapes).

export type Color = string; // "#rrggbb"

export type Action =
  | { cmd: string }
  | { keys: string | KeysHold }
  | { page: string }
  | { folder: string }
  | { back: boolean }
  /** A profile name, or "next" | "prev" | "pick" within the active setup (`profile_cycle`). */
  | { profile: string }
  /** Switch setup: a setup name, or "next" | "prev" | "pick" (capability `setup_action`). */
  | { setup: string }
  /** Hybrid setups: pin the live profile or release the pin (capability `pin`). */
  | { pin: 'toggle' | 'release' }
  | { volume: string | ({ level: string } & AudioTarget) } // "+2", "-2", "40" or "{value}"
  | { mute: Mute | ({ state: Mute } & AudioTarget) }
  | { session: number } // slot of a Claude Code session
  | { sessions: 'next' | 'prev' } // scroll the Claude Code session keys a page
  | { obs: ObsAction } // OBS Studio over obs-websocket (capability `obs`)
  /** The media player; without `player`, the one playing (capability `media`). */
  | { media: MediaCommand | { command: MediaCommand; player?: string } }
  /** Run the timer called `name`, else the unnamed one (capability `timer`). */
  | { timer: TimerCommand | { command: TimerCommand; name?: string } }
  | { homeassistant: HaAction } // Home Assistant over its websocket API (capability `homeassistant`)
  | { hoxc: HoxcAction }; // hox-commander sessions (capability `hoxc`)

export type TimerCommand = 'toggle' | 'reset';

export type MediaCommand = 'playpause' | 'play' | 'pause' | 'stop' | 'next' | 'prev';

export type Mute = 'toggle' | 'on' | 'off';

export type ObsSwitch = 'toggle' | 'start' | 'stop';

/** One request to OBS Studio. `mute`/`source` state omitted = toggle; `source` scene omitted =
 * the program scene; `volume` level as for `volume`. */
export type ObsAction =
  | { scene: string }
  | { scenes: 'next' | 'prev' }
  | { record: ObsSwitch | 'pause' }
  | { stream: ObsSwitch }
  | { replay: ObsSwitch | 'save' }
  | { virtualcam: ObsSwitch }
  | { mute: { input: string; state?: Mute } }
  | { volume: { input: string; level: string } }
  | { source: { name: string; scene?: string; state?: Mute } }
  | { hotkey: string };

/** What an `obs` widget shows; `name` is a scene (tally) or, for `mute`, an input. */
export type ObsShow = 'scene' | 'record' | 'stream' | 'replay' | 'virtualcam' | 'mute';

/** `[obs]`: the websocket server (url default `ws://127.0.0.1:4455`). */
export interface ObsSettings {
  url?: string;
  password?: string;
}

/** `get_obs`: the connection, and OBS's scenes and audio inputs (empty while disconnected). */
export interface ObsInfo {
  connected: boolean;
  error?: string;
  version?: string;
  scenes: string[];
  inputs: string[];
  /** The program scene. */
  scene?: string;
}

/** One service call to Home Assistant. Entities are ids like `light.desk`; `level` as for
 * `volume` ("+10", "-10", "40" or "{value}"). */
export type HaAction =
  | { toggle: string }
  | { turn_on: string }
  | { turn_off: string }
  | { brightness: { entity: string; level: string } }
  | { volume: { entity: string; level: string } }
  /** A cover's position: 100 open, 0 closed. */
  | { position: { entity: string; level: string } }
  | { stop: string }
  | { call: { service: string; entity?: string; data?: Record<string, unknown> } };

/** `[homeassistant]`: the address (default `http://homeassistant.local:8123`) and a long-lived
 * access token. */
export interface HaSettings {
  url?: string;
  token?: string;
}

/** `get_homeassistant`: the connection, and every entity (empty while disconnected). */
export interface HaInfo {
  connected: boolean;
  error?: string;
  version?: string;
  entities: HaEntity[];
}

export interface HaEntity {
  id: string;
  /** The friendly name. */
  name?: string;
  state: string;
}

/** What a `hoxc` action does. */
export type HoxcVerb = 'open' | 'read' | 'interrupt' | 'stop' | 'resume' | 'archive' | 'allow' | 'deny' | 'send' | 'new' | 'next' | 'prev' | 'wake' | 'switch' | 'wait' | 'review';

export type HoxcAgent = 'claude' | 'codex' | 'opencode';

/** One request to hox-commander. `session`: left out, the session on the key or dial the action
 * is bound to (else the first that needs you); `"attention"`, the first that needs you; or an id.
 * Which fields a verb takes is checked by `hoxcProblem` (lib/hoxc.ts), as in masterhub-core. */
export interface HoxcAction {
  do: HoxcVerb;
  session?: string;
  /** `send`: the message; `new`: the first message (up to 4000 characters). */
  text?: string;
  /** `new`: a project name or id. */
  project?: string;
  /** `new`, `wake`: a machine name or id. */
  machine?: string;
  /** `new` only. */
  agent?: HoxcAgent;
  model?: string;
}

/** Which sessions fill the slots of `hoxc_session` widgets. */
export type HoxcView = 'active' | 'attention' | 'unread' | 'pinned' | 'recent';
/** A usage limit window. */
export type HoxcBucket = 'five_hour' | 'seven_day';

/** `[hoxc]`: the hub (default from `HOXC_HUB_URL` or hox-commander's own config on this machine),
 * its PIN, and the keypad prompts and Base light (both default on). */
export interface HoxcSettings {
  url?: string;
  pin?: string;
  popup?: boolean;
  status?: boolean;
}

/** A machine, project or account, for suggestions. */
export interface HoxcName {
  id: string;
  name: string;
}

/** `get_hoxc`: the connection and what the hub knows (lists empty while disconnected). */
export interface HoxcInfo {
  connected: boolean;
  url?: string;
  error?: string;
  /** The name the hub knows this machine by. */
  device?: string;
  /** Live sessions, and those of them waiting for you. */
  active: number;
  attention: number;
  machines: HoxcName[];
  projects: HoxcName[];
  accounts: HoxcName[];
}

/** `keys` as a table: the combo is held for `hold` ms (capability `hold`). */
export interface KeysHold {
  combo: string;
  hold?: number;
}

/** What a volume or mute action controls; none set is the default output. Devices are
 * "default" or a name, apps a program name, groups an `audio_group` name. */
export interface AudioTarget {
  output?: string;
  input?: string;
  app?: string;
  group?: string;
}

export interface AudioGroup {
  name: string;
  apps?: string[];
  steam?: boolean;
}

/** `get_audio`: apps playing audio now and the devices. */
export interface AudioInfo {
  apps: string[];
  outputs: string[];
  inputs: string[];
}

export interface AgentSessionWidget {
  kind: 'agent_session';
  provider?: string;
  instance?: string;
  /** Zero-based position in the matching sessions. */
  slot?: number;
  view?: 'all' | 'recent' | 'attention';
  /** Reserve presses for opening the displayed session. */
  navigate?: boolean;
}

/** `refresh` (seconds) needs capability `widget_refresh`. */
export type Widget = (
  | { kind: 'clock'; format?: string }
  | { kind: 'cpu_usage' }
  | { kind: 'cpu_temp' }
  | { kind: 'ram_usage' }
  | { kind: 'gpu_usage' }
  | { kind: 'gpu_temp' }
  | { kind: 'volume' }
  | { kind: 'now_playing' }
  | AgentSessionWidget
  | { kind: 'claude_session'; slot?: number }
  | { kind: 'obs'; show: ObsShow; name?: string }
  /** Stopwatch, or with `duration` (seconds) a countdown (capability `timer`). */
  | { kind: 'timer'; name?: string; duration?: number }
  | { kind: 'homeassistant'; entity: string }
  /** A hox-commander session (capability `hoxc`); `machine`, `project`, `agent` narrow the list. */
  | { kind: 'hoxc_session'; slot?: number; view?: HoxcView; machine?: string; project?: string; agent?: HoxcAgent }
  /** An account's usage limit; the first Claude account when `account` is left out. */
  | { kind: 'hoxc_usage'; account?: string; bucket?: HoxcBucket }
  /** A runner machine: online, offline or waking. */
  | { kind: 'hoxc_machine'; machine: string }
) & { refresh?: number };

export type ImageFit = 'fit' | 'fill' | 'center';

export interface Face {
  label?: string;
  /** A built-in Lucide icon by name, shown when there is no image (capability `icons`). */
  icon?: string;
  image?: string;
  background?: Color;
  text_color?: Color;
  /** Outline for now-playing text over cover art (default black; capability `face_outline`). */
  outline_color?: Color;
  widget?: Widget;
  /** Image placement (capability `face_fit`). */
  fit?: ImageFit;
  label_over_image?: boolean;
}

/** When a key's or the dial's `active` face or an LED rule applies (capability `conditions`):
 * while a target is muted (`{}` = default output), while an OBS widget would light up, while a
 * Home Assistant entity is on or in a state, or while
 * a shell command exits with 0 (checked every 2 s). Exactly one key. */
export type Condition =
  | { muted: AudioTarget }
  | { obs: { show: ObsShow; name?: string } }
  /** While the entity is in `state`, or without one, while it is on (capability `homeassistant`). */
  | { homeassistant: { entity: string; state?: string } }
  | { command: string };

/** `when` and `active`: while the condition holds, the fields `active` sets replace the face's. */
export interface FaceState {
  when?: Condition;
  active?: Face;
}

export interface KeyConfig extends Face, FaceState {
  index: number;
  press?: Action;
  release?: Action;
  /** Capability `key_long_press`. With it, `press` and `release` run when the key comes up early. */
  long_press?: Action;
}

/** `long_press_ms` when unset (as `LONG_PRESS_MS` in masterhub-core). */
export const LONG_PRESS_MS = 600;

export interface Page {
  name: string;
  key?: KeyConfig[];
}

export interface DialConfig extends Face, FaceState {
  cw?: Action;
  ccw?: Action;
  press?: Action;
  release?: Action;
  /** Capability `long_press`. */
  long_press?: Action;
}

export interface KnobConfig {
  index: number;
  cw?: Action;
  ccw?: Action;
  press?: Action;
  release?: Action;
}

export interface FaderConfig {
  index: number;
  change?: Action;
}

export type Side = 'left' | 'right';

export interface RollerConfig {
  side: Side;
  away?: Action;
  toward?: Action;
}

export type LedModule = 'base' | 'fader' | 'knob';
/** One level for the module, or one per LED (in colour order). */
export type LedBrightness = Partial<Record<LedModule, number | number[]>>;
export type Screen = 'keypad' | 'dial';
/** One level for both screens, or one each (capability `module_brightness`). */
export type Backlight = number | Partial<Record<Screen, number>>;

export interface Leds {
  base?: Color;
  fader?: Color | Color[];
  knob?: Color | Color[];
  /** 0..100 for every module, or per module or LED (capability `module_brightness`); 0 = off. */
  brightness?: number | LedBrightness;
  /** Knob rings show the volume level of their turn action (capability `knob_volume`). */
  knob_volume?: boolean;
  /** Knob rings change colour while their turn action's target is muted (capability `knob_mute_red`). */
  knob_mute_red?: boolean;
  /** Colour for `knob_mute_red` (capability `knob_mute_color`), red when unset. */
  knob_mute_color?: string;
  /** `[[leds.rule]]` (capability `conditions`). A profile's list replaces the global one. */
  rule?: LedRule[];
}

export type LedZone = 'base' | { knob: number } | { fader: number };
export type LedEffect = 'off' | 'static' | 'breathing' | 'strobe' | 'spring' | 'cycling' | 'random' | 'wave' | 'water' | 'rainbow';

/** LEDs that change while `when` holds; for the same LED a later rule wins. */
export interface LedRule {
  when: Condition;
  led: LedZone | LedZone[];
  color?: Color;
  effect?: LedEffect;
  /** 0..100; 0 turns the LED off. */
  brightness?: number;
}

/** Base LED settings for session status and setup changes. */
export interface StatusLeds {
  enabled?: boolean;
  attention?: Color;
  ready?: Color;
  working?: Color;
  /** Order of the session keys. */
  sort?: 'started' | 'changed' | 'urgent';
  /** Base LED blinks twice on a setup change (default true; capability `blink_on_setup`). */
  blink_on_setup?: boolean;
  /** Opt in to attention alerts from session sources. */
  source_attention?: boolean;
}

export interface Profile {
  name: string;
  /** The app rule: window classes / exe names with `*` wildcards (shared by every setup). */
  apps?: string[];
  /** Controls this profile does not set come from this profile (capability `base`). */
  base?: string;
  /** Avatar colour (UI only). */
  color?: Color;
  /** Description (templates, cards). */
  about?: string;
  /** Listed under Games; unset = when one of `apps` is a Steam game (`steam_app_*`). */
  game?: boolean;
  leds?: Leds;
  page?: Page[];
  folder?: Page[];
  dial?: DialConfig;
  fader?: FaderConfig[];
  knob?: KnobConfig[];
  roller?: RollerConfig[];
  /** Modules with controls of their own in this profile (capability `module_controls`). */
  module?: ModuleConfig[];
}

/** The controls of a profile, or of one module in it. */
export type ControlSet = Pick<Profile, 'page' | 'folder' | 'dial' | 'fader' | 'knob' | 'roller'>;

/**
 * One module's own controls in a profile, by serial (a second keypad with its own pages). A
 * module without one shows the profile's controls. They do not fall through to the profile,
 * to a base profile or to pinned keys.
 */
export interface ModuleConfig extends ControlSet {
  serial: string;
  /** Name shown in the app ("Left keypad"). */
  name?: string;
  /** Lights of this module's own, over the profile's per field (capability `module_leds`). */
  leds?: Leds;
}

export type Orientation = 'auto' | 'portrait' | 'landscape' | 'portrait_flipped' | 'landscape_flipped';

/** A key shown on every page of every profile except those in `except`. */
export interface PinnedKey extends KeyConfig {
  except?: string[];
  /** Hidden in every profile of these setups (capability `except_setups`). */
  except_setups?: string[];
}

export type SetupMode = 'follow' | 'manual' | 'hybrid';
export type ReleasePolicy = 'same_trigger' | 'timeout' | 'next_app';

/** `[[setup]]`: profiles in priority (follow) or cycle (manual) order. */
export interface Setup {
  name: string;
  mode?: SetupMode;
  profiles?: string[];
  /** follow/hybrid: used when no rule matches; never in `profiles`. */
  fallback?: string;
  color?: Color;
  /** Global shortcut that switches to this setup. */
  shortcut?: string;
  show_on_dial?: boolean;
  // manual
  wrap?: boolean;
  next?: string;
  prev?: string;
  // hybrid
  pin?: string;
  release?: ReleasePolicy;
  /** Minutes, for `release = "timeout"`. */
  release_after?: number;
}

export type Density = 'compact' | 'comfortable';

export interface Feedback {
  toast?: boolean;
  dial?: boolean;
  led?: boolean;
  in_fullscreen?: boolean;
}

/** `[app]`: GUI-only settings, ignored by the service. */
export interface AppSettings {
  /** A theme id, or "system" (follow the OS between theme_dark and theme_light). */
  theme?: string;
  theme_dark?: string;
  theme_light?: string;
  density?: Density;
  reduce_motion?: 'system' | 'on' | 'off';
  first_run_done?: boolean;
  feedback?: Feedback;
  /** Which switches get the toast: your own (default), every change, or none. */
  overlay?: 'switches' | 'all' | 'off';
  /** `masterhubd mcp` (the MCP server for AI agents) runs only when true. */
  mcp?: boolean;
}

/** `[[base]]`: one Base's own settings, over the global ones. */
export interface BaseConfig {
  serial: string;
  /** This Base's orientation; the global `orientation` when unset. */
  orientation?: Orientation;
}

export interface Config {
  app?: AppSettings;
  font?: string;
  backlight: Backlight;
  /** Minutes without hub input before blanking (capability `idle_minutes`). */
  idle_minutes?: number;
  hyprland_dpms?: boolean;
  /** How long `long_press` waits, ms (capability `key_long_press`). */
  long_press_ms?: number;
  leds?: Leds;
  status?: StatusLeds;
  orientation?: Orientation;
  /** Settings of one Base, by serial (capability `base_orientation`). */
  base?: BaseConfig[];
  upright?: boolean;
  pinned?: PinnedKey[];
  setup?: Setup[];
  profile?: Profile[];
  audio_group?: AudioGroup[];
  obs?: ObsSettings;
  homeassistant?: HaSettings;
  hoxc?: HoxcSettings;
}

export interface Placement {
  col: number;
  row: number;
  cols: number;
  rows: number;
  rotation: number;
}

export type ModuleKind = 'base' | 'keypad' | 'fader' | 'knob' | 'roller' | 'dial';

export interface ModuleState {
  kind: ModuleKind;
  serial: string;
  /** Serial of the Base it sits on (its own for a Base); unset with no Base above it, or from
   *  a service that knows only one Base. */
  base?: string;
  /** A Base's rotation on the desk, as `HubState.rotation` (Bases only). */
  rotation?: number;
  /** A keypad turned 180° from the first keypad: its config key `n` is hardware key `14 - n`. */
  key_turn?: number;
  socket?: string;
  placement?: Placement;
  firmware?: string;
  /** The module ignores software mode until replugged (capability `needs_replug`). */
  needs_replug?: boolean;
  /** The firmware is older than this version, which the service needs (capability `firmware_update`). */
  firmware_update?: string;
}

export interface HubState {
  profile: string;
  page: string;
  in_folder: boolean;
  /** Connected keypads with their own pages, by serial. Others use page and in_folder above. */
  module_pages?: Record<string, { page: string; in_folder: boolean }>;
  horizontal: boolean;
  rotation: number;
  active_app?: string;
  /** The active setup (services with capability `setups`). */
  setup?: string;
  /** Why the live profile is live. */
  reason?: Reason;
  /** Hybrid setups: the pinned profile. */
  pinned?: PinState;
}

/** Serialised with `#[serde(tag = "kind", rename_all = "snake_case")]`. */
export type Reason =
  | { kind: 'rule'; pattern: string; index: number }
  | { kind: 'fallback' }
  | { kind: 'manual' }
  | { kind: 'pin' }
  | { kind: 'action' };

export interface PinState {
  profile: string;
  /** Unix seconds. */
  since?: number;
}

/**
 * What the running service implements beyond the 0.8 baseline (`GetCapabilities`). The UI hides
 * or disables controls whose capability is missing. Unknown strings are allowed.
 */
export type Capability =
  | 'setups'
  | 'base'
  | 'hold'
  | 'long_press'
  | 'key_long_press'
  | 'timer'
  | 'icons'
  | 'setup_action'
  | 'profile_cycle'
  | 'pin'
  | 'except_setups'
  | 'session_sources_v1'
  | 'blink_on_setup'
  | 'knob_volume'
  | 'face_fit'
  | 'face_outline'
  | 'widget_refresh'
  | 'identify'
  | 'needs_replug'
  | 'firmware_update'
  | 'system_info'
  | 'preview_profile'
  | 'release_claim'
  | 'claim_details'
  | 'module_brightness'
  | 'obs'
  | 'homeassistant'
  | 'hoxc'
  | 'conditions'
  | 'knob_mute_red'
  | 'knob_mute_color'
  | 'module_controls'
  | 'module_leds'
  | 'base_orientation'
  | 'media'
  | 'idle_minutes'
  | 'hyprland_dpms'
  | 'session_note';

/** Controls a live-surface client or integration claims. */
export interface Controls {
  keys?: number[];
  dial?: boolean;
  knobs?: number[];
  /** 0 = left, 1 = right. */
  rollers?: number[];
  faders?: number[];
  leds?: string[];
}

/** A claim on the hub (`hub:claim` events / `ClaimState`). */
export interface ClaimInfo {
  claim: number;
  name: string;
  active: boolean;
  owns: Controls;
  key_turn?: number;
  dial_turn?: number;
  // capability `claim_details`
  priority?: number;
  apps?: string[];
  pid?: number;
  program?: string;
}

export interface InputMsg {
  serial: string;
  control: 'key' | 'fader' | 'knob' | 'roller' | 'dial';
  index: number;
  event: string;
  value?: number;
}

export interface Display {
  serial: string;
  target: number;
  src: string;
}

export interface Snapshot {
  online: boolean;
  config?: Config;
  config_path?: string;
  modules: ModuleState[];
  state?: HubState;
  displays: Display[];
  /** Missing from older apps/services: treated as empty. */
  capabilities?: string[];
}

export type Selection =
  | { kind: 'none' }
  | { kind: 'module'; serial: string }
  | { kind: 'key'; index: number }
  | { kind: 'dial' }
  | { kind: 'knob'; index: number }
  | { kind: 'fader'; index: number }
  | { kind: 'roller'; side: Side };

export const TARGET_DIAL = 255;

/** A game mode `masterhub-games` knows (docs/GAME_MODES.md). */
export interface GameStatus {
  game: string;
  title: string;
  about: string;
  /** Steam app id: a profile following `steam_app_<id>` is the same game. */
  steam: number | null;
  enabled: boolean;
  /** The configured or detected install folder. */
  path: string | null;
  /** Its look's assets were extracted from the user's install (or it needs none). */
  assets: boolean;
}

/** One thing setting up a game does, shown for approval. */
export type GameStep =
  | { kind: 'cet_bridge'; path: string }
  | { kind: 'deadlock_cfg'; path: string }
  | { kind: 'deadlock_icons'; from: string; to: string }
  | { kind: 'wow_addon'; path: string }
  | { kind: 'enable' };

export interface GamePlan {
  game: string;
  title: string;
  path: string | null;
  /** The folder was found through Steam. */
  detected: boolean;
  steps: GameStep[];
  notes: string[];
  error: string | null;
}
