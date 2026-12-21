// Browser-only stand-in for the Tauri backend, serving a snapshot of a real hub (dev builds only).
//
// Commands are looked up in the per-area handler files first (handlers/*.ts, one per work
// package, so areas never edit the same mock file), then in the base commands below.
// An area module exports `handlers` and optionally `init(ctx)` (once, before the app starts:
// apply URL switches to the shared snapshot) and `onSnapshot(ctx)` (each time the app asks for
// the snapshot, with listeners registered: schedule events). Nobody overrides `snapshot` itself,
// so every URL switch composes: `?service=…`, `?modules=none`, `?replug`, `?vendor`, `?firstrun`,
// `?demo=claim`, `?states=…`, `?claims=none`, `?hooks=missing`, `?game=…`, `?caps=none`, `?obs=off`, `?ha=off`, `?ha=many`, `?hoxc=off`.

import sample from './snapshot.json';
import type { Face, Snapshot } from '../types';
import { orientationOf } from '../orientation';
import type { UserThemeFile } from '../theme/theme.svelte';
import * as editor from './handlers/editor';
import * as global from './handlers/global';
import * as inspector from './handlers/inspector';
import * as library from './handlers/library';
import * as profiles from './handlers/profiles';
import * as setups from './handlers/setups';
import * as system from './handlers/system';

type Handler = (e: { payload: unknown }) => void;

/** What a handler gets besides the command's arguments. */
export interface MockContext {
  snapshot: Snapshot;
  emit: (event: string, payload: unknown) => void;
}
export type MockCommand = (args: Record<string, unknown> | undefined, ctx: MockContext) => unknown;
export type MockHandlers = Record<string, MockCommand>;
/** What a handler file exports. */
export interface MockModule {
  handlers: MockHandlers;
  init?: (ctx: MockContext) => void;
  onSnapshot?: (ctx: MockContext) => void;
}

const listeners: Record<string, Handler[]> = {};
const emit = (event: string, payload: unknown) => (listeners[event] ?? []).forEach((h) => h({ payload }));
// A git-ignored `snapshot.local.json` (e.g. your own config) replaces the sample when present.
const local = Object.values(import.meta.glob('./snapshot.local.json', { eager: true, import: 'default' }))[0];
const snapshot = structuredClone(local ?? sample) as unknown as Snapshot;

/** Every capability, so design work sees every control; `?caps=none` hides them. */
const ALL_CAPABILITIES = ['setups', 'base', 'hold', 'long_press', 'key_long_press', 'idle_minutes', 'timer', 'icons', 'setup_action', 'profile_cycle', 'pin', 'except_setups', 'blink_on_setup', 'knob_volume', 'face_fit', 'face_outline', 'widget_refresh', 'identify', 'needs_replug', 'firmware_update', 'system_info', 'preview_profile', 'release_claim', 'claim_details', 'module_brightness', 'obs', 'homeassistant', 'hoxc', 'conditions', 'knob_mute_red', 'knob_mute_color', 'module_controls', 'module_leds', 'base_orientation', 'media', 'session_note', 'session_sources_v1'];
const params = typeof location === 'undefined' ? new URLSearchParams() : new URLSearchParams(location.search);
snapshot.capabilities = params.get('caps') === 'none' ? [] : (snapshot.capabilities ?? ALL_CAPABILITIES);

const ctx: MockContext = { snapshot, emit };
const modules: MockModule[] = [editor, inspector, setups, profiles, library, global, system];
const areas: MockHandlers[] = modules.map((m) => m.handlers);
for (const m of modules) m.init?.(ctx);

export function listen(event: string, handler: Handler) {
  (listeners[event] ??= []).push(handler);
}

/** A rough browser rendering of a key face, standing in for the Rust renderer. */
function preview(face: Face): string {
  const c = document.createElement('canvas');
  c.width = c.height = 144;
  const g = c.getContext('2d')!;
  g.fillStyle = face.background ?? '#000';
  g.fillRect(0, 0, 144, 144);
  g.fillStyle = face.text_color ?? '#fff';
  g.font = '600 34px Inter Variable, sans-serif';
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  const w = face.widget;
  const hoxc = w?.kind === 'hoxc_session' ? `Session ${(w.slot ?? 0) + 1}` : w?.kind === 'hoxc_usage' ? (w.bucket === 'seven_day' ? '7d 31%' : '5h 42%') : w?.kind === 'hoxc_machine' ? w.machine || 'Machine' : '';
  const live = hoxc || (w?.kind === 'claude_session' ? `Session ${(w.slot ?? 0) + 1}` : w?.kind === 'homeassistant' ? 'On' : w?.kind === 'obs' ? (w.show === 'scene' ? (w.name ?? 'Live') : w.show === 'record' || w.show === 'stream' ? '0:42' : w.show) : w?.kind === 'timer' ? (w.duration ? '5:00' : '0:00') : w ? '42%' : '');
  g.fillText(face.label ?? (live || face.icon || ''), 72, 72, 130);
  return c.toDataURL();
}

/** Example user themes from `<config dir>/themes/`: one valid, one rejected (it tries `url(`). */
const userThemes: UserThemeFile[] = [
  {
    file: 'orchid.json',
    json: JSON.stringify({
      $schema: './theme.schema.json',
      schemaVersion: 1,
      id: 'orchid',
      name: 'Orchid',
      author: 'Example',
      description: 'Dark, with a pink accent: a two-colour user theme.',
      appearance: 'dark',
      inherits: 'dark',
      tokens: { color: { accent: '#F07FD0', accentFill: '#C2459F' } },
    }),
  },
  {
    file: 'broken.json',
    json: JSON.stringify({ schemaVersion: 1, id: 'broken', name: 'Broken', appearance: 'dark', inherits: 'dark', tokens: { color: { bg: "url('https://example.com/bg.png')" } } }),
  },
];

/** What each Base's tilt sensor says (its rotation at start), for `auto`. */
const sensed = new Map<string, number>();
const ROTATION: Record<string, number> = { portrait: 0, landscape: 90, portrait_flipped: 180, landscape_flipped: 270 };

/** Turn every Base as the service would after a config change: its own orientation, else the global one. */
function turnBases() {
  if (!snapshot.config) return;
  let changed = false;
  for (const m of snapshot.modules) {
    if (m.kind !== 'base') continue;
    if (!sensed.has(m.serial)) sensed.set(m.serial, m.rotation ?? snapshot.state?.rotation ?? 90);
    const r = ROTATION[orientationOf(snapshot.config, m.serial)] ?? sensed.get(m.serial)!;
    if (m.rotation !== r) changed = true;
    m.rotation = r;
  }
  if (!changed) return;
  const main = snapshot.modules.find((m) => m.kind === 'base');
  if (main && snapshot.state) snapshot.state = { ...snapshot.state, rotation: main.rotation ?? 90, horizontal: (main.rotation ?? 90) % 180 === 90 };
  emit('hub:modules', snapshot.modules.map((m) => ({ ...m })));
  if (snapshot.state) emit('hub:state', snapshot.state);
}

async function base(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
    case 'snapshot':
      for (const m of modules) m.onSnapshot?.(ctx);
      return snapshot;
    case 'save_config':
      snapshot.config = args?.config as Snapshot['config'];
      console.info('[mock] save_config', args?.config);
      turnBases();
      return;
    case 'set_profile':
      snapshot.state = { ...snapshot.state!, profile: args?.name as string, page: '', reason: { kind: 'action' } };
      emit('hub:state', snapshot.state);
      return;
    case 'show_page':
      snapshot.state = { ...snapshot.state!, page: args?.name as string };
      emit('hub:state', snapshot.state);
      return;
    case 'set_setup':
      snapshot.state = { ...snapshot.state!, setup: args?.name as string };
      emit('hub:state', snapshot.state);
      return;
    case 'preview_face':
      return preview(args?.face as Face);
    case 'open_window_classes':
      return ['firefox', 'com.mitchellh.ghostty', 'obs', 'steam', 'code-oss', 'blender'];
    case 'audio_info':
      return { apps: ['Discord', 'firefox', 'spotify'], outputs: ['Speakers', 'Headphones'], inputs: ['USB Microphone', 'Webcam'] };
    case 'obs_info':
      if (params.get('obs') === 'off') return { connected: false, error: 'connection refused (is OBS running?)', scenes: [], inputs: [] };
      return { connected: true, version: '31.0.2', scenes: ['Starting soon', 'Live', 'BRB', 'Ending'], inputs: ['Mic/Aux', 'Desktop Audio'], scene: 'Live' };
    case 'homeassistant_info':
      if (params.get('ha') === 'off') return { connected: false, error: 'the access token was refused (Invalid access token or password)', entities: [] };
      // `?ha=many`: a large install, where suggestions change as you type.
      const many = params.get('ha') === 'many' ? Array.from({ length: 80 }, (_, i) => ({ id: `light.lamp_${String(i).padStart(2, '0')}`, name: `Lamp ${i}`, state: 'off' })) : [];
      return {
        connected: true,
        version: '2026.12.1',
        entities: [
          ...many,
          { id: 'light.desk', name: 'Desk lamp', state: 'on' },
          { id: 'light.living_room', name: 'Living room', state: 'off' },
          { id: 'switch.fan', name: 'Desk fan', state: 'off' },
          { id: 'scene.movie_night', name: 'Movie night', state: 'unknown' },
          { id: 'script.goodnight', name: 'Goodnight', state: 'off' },
          { id: 'media_player.living_room', name: 'Living room speaker', state: 'playing' },
          { id: 'cover.office_blind', name: 'Office blind', state: 'open' },
          { id: 'sensor.office_temperature', name: 'Office temperature', state: '21.5' },
          { id: 'alarm_control_panel.home', name: 'Alarm', state: 'disarmed' },
        ],
      };
    case 'hoxc_info':
      if (params.get('hoxc') === 'off') return { connected: false, url: 'https://hub.example', error: 'connection refused', active: 0, attention: 0, machines: [], projects: [], accounts: [] };
      return {
        connected: true,
        url: 'https://hub.example',
        device: 'workstation',
        active: 3,
        attention: 1,
        machines: [{ id: 'm1', name: 'workstation' }, { id: 'm2', name: 'nas' }, { id: 'm3', name: 'laptop' }],
        projects: [{ id: 'p1', name: 'my-project' }, { id: 'p2', name: 'website' }, { id: 'p3', name: 'dotfiles' }],
        accounts: [{ id: 'a1', name: 'Personal' }, { id: 'a2', name: 'Work' }],
      };
    case 'themes_list':
      return userThemes;
    case 'themes_dir':
      return '/home/you/.config/openmasterhub/themes';
    case 'start_service':
    case 'restart_service':
      return;
    default:
      console.info('[mock] unhandled command', cmd, args);
      return;
  }
}

export async function invoke(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  for (const h of areas) if (cmd in h) return h[cmd](args, ctx);
  return base(cmd, args);
}

// Simulated input, so the live-feedback design can be judged: press `i` in the browser.
if (typeof window !== 'undefined') {
  window.addEventListener('keydown', (e) => {
    if (e.key !== 'i' || (e.target as HTMLElement).tagName === 'INPUT' || e.ctrlKey || e.metaKey) return;
    const keypad = snapshot.modules.find((m) => m.kind === 'keypad');
    if (keypad) emit('hub:input', { serial: keypad.serial, control: 'key', index: Math.floor(Math.random() * 15), event: 'down' });
  });
}
