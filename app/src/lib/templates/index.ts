// Templates: profiles, setups and single-control fragments. Plain JSON in `library/templates/` at
// the repo root (no game assets: game modes read artwork from the user's install), bundled at
// build time; `sync.svelte.ts` adds the ones merged since. Library and first run read this through
// `listTemplates` and `instantiate`. Format and review rules: `library/README.md`.

import type { Config, DialConfig, FaderConfig, KnobConfig, ModuleKind, ModuleState, Profile, RollerConfig, Setup, SetupMode } from '../types';

export type TemplateKind = 'profile' | 'setup' | 'control';

/** Controls a control template sets; merged into a profile by the caller. */
export interface ControlsFragment {
  dial?: DialConfig;
  knob?: KnobConfig[];
  fader?: FaderConfig[];
  roller?: RollerConfig[];
}

/** A setup template: `profiles` and `fallback` are ids of profile templates. */
export interface SetupTemplate {
  name: string;
  mode: SetupMode;
  color?: string;
  profiles: string[];
  fallback?: string;
  wrap?: boolean;
  show_on_dial?: boolean;
}

/**
 * Who made a template or integration: the credit shown in the library. A click on it opens `url`,
 * else copies `handle` (a nickname on a service such as Discord), else opens the GitHub profile.
 */
export interface Author {
  name: string;
  github?: string;
  url?: string;
  handle?: { service: string; name: string };
}

/** What a click on a credit does; `hint` names it ("github.com/jane-doe", "Discord name jane.doe"). */
export type CreditAction = { kind: 'open'; url: string; hint: string } | { kind: 'copy'; text: string; hint: string };

export function creditAction(a: Author | undefined): CreditAction | undefined {
  const short = (url: string) => url.replace(/^https:\/\/(www\.)?/, '').replace(/\/$/, '');
  if (a?.url) return { kind: 'open', url: a.url, hint: short(a.url) };
  if (a?.handle) return { kind: 'copy', text: a.handle.name, hint: `${a.handle.service} name ${a.handle.name}` };
  if (a?.github) return { kind: 'open', url: `https://github.com/${a.github}`, hint: `github.com/${a.github}` };
  return undefined;
}

export interface Template {
  id: string;
  kind: TemplateKind;
  name: string;
  about: string;
  category: string;
  /** Modules the template uses; the gallery warns about the ones the hub lacks. */
  needs: ModuleKind[];
  author?: Author;
  /** The template's own version, `1.0.0`; raised when its content changes. */
  version?: string;
  /** Extra search words. */
  tags?: string[];
  /** Oldest app version that understands it; older apps skip it when syncing. */
  min_app?: string;
  profile?: Profile;
  setup?: SetupTemplate;
  controls?: ControlsFragment;
}

export interface InstantiateOptions {
  /** Name of the new profile or setup (made unique against `config`). */
  name?: string;
  /** App rule for a profile template (default: the template's own). */
  apps?: string[];
  /** Base profile (default: none). */
  base?: string;
}

/** What `instantiate` produced: profiles to append, a setup to add, controls to merge. */
export interface Instantiated {
  profiles: Profile[];
  setup?: Setup;
  controls?: ControlsFragment;
}

/** Profile templates first in the order the gallery shows them. */
const PROFILE_ORDER = ['blender', 'streaming', 'godot', 'volume-mixer', 'desktop-media', 'claude-sessions', 'hox-commander', 'desktop-fallback'];
function order(t: Template): number {
  const i = PROFILE_ORDER.indexOf(t.id);
  return i < 0 ? 100 : i;
}

const files = import.meta.glob<Template>('../../../../library/templates/*.json', { eager: true, import: 'default' });
const bundled: Template[] = Object.values(files);
const sorted = (list: Template[]) => [...list].sort((a, b) => order(a) - order(b) || a.name.localeCompare(b.name));
let all: Template[] = sorted(bundled);

/** Replace the synced templates: they win over a bundled one with the same id, the other bundled ones stay. */
export function setSynced(list: Template[]): void {
  const ids = new Set(list.map((t) => t.id));
  all = sorted([...bundled.filter((t) => !ids.has(t.id)), ...list]);
}

/** The project's own name as an author; everything else is a community contribution. */
export const OFFICIAL = 'OpenMasterHUB';
export const isCommunity = (a: Author | undefined) => !!a && a.name !== OFFICIAL;

/** Every shell command (`cmd` action) in a template, in order, without repeats. */
export function commandsOf(t: unknown): string[] {
  const out = new Set<string>();
  const walk = (v: unknown) => {
    if (Array.isArray(v)) return v.forEach(walk);
    if (!v || typeof v !== 'object') return;
    for (const [k, x] of Object.entries(v)) {
      if (k === 'cmd' && typeof x === 'string') out.add(x);
      else walk(x);
    }
  };
  walk(t);
  return [...out];
}

export function listTemplates(kind: TemplateKind): Template[] {
  return all.filter((t) => t.kind === kind);
}

export function getTemplate(id: string): Template | undefined {
  return all.find((t) => t.id === id);
}

const MODULE_NAMES: Record<ModuleKind, string> = { base: 'base', keypad: 'keypad', fader: 'faders', knob: 'knobs', roller: 'rollers', dial: 'dial' };
export const moduleName = (k: ModuleKind) => MODULE_NAMES[k];

/** Module names for chips: "Keypad", "Dial", "Knobs". */
export function needsLabels(t: Template): string[] {
  return t.needs.map((k) => MODULE_NAMES[k].replace(/^./, (c) => c.toUpperCase()));
}

/** Modules the template needs that none of `modules` provides. */
export function missingModules(t: Template, modules: Pick<ModuleState, 'kind'>[]): ModuleKind[] {
  return t.needs.filter((k) => !modules.some((m) => m.kind === k));
}

/** "Uses faders, you have none: they will be skipped"; undefined when nothing is missing. */
export function moduleWarning(t: Template, modules: Pick<ModuleState, 'kind'>[]): string | undefined {
  const missing = missingModules(t, modules);
  if (!missing.length) return undefined;
  const names = missing.map(moduleName);
  const list = names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0];
  return `Uses ${list}, you have none: ${missing.length > 1 ? 'they' : 'it'} will be skipped`;
}

/** `name`, or `name 2`, `name 3` … when taken. */
export function uniqueName(taken: Iterable<string>, name: string): string {
  const set = new Set(taken);
  if (!set.has(name)) return name;
  let n = 2;
  while (set.has(`${name} ${n}`)) n++;
  return `${name} ${n}`;
}

function copy<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

/**
 * A template as new config pieces; nothing is written to `config`. Names are unique against its
 * profiles and setups (a setup template's profiles are named after their templates).
 */
export function instantiate(template: Template, config: Config, opts: InstantiateOptions = {}): Instantiated {
  const taken = new Set((config.profile ?? []).map((p) => p.name));
  if (template.kind === 'control') return { profiles: [], controls: copy(template.controls ?? {}) };

  if (template.kind === 'profile' && template.profile) {
    const p = copy(template.profile);
    p.name = uniqueName(taken, opts.name?.trim() || p.name);
    if (opts.apps) p.apps = opts.apps.length ? opts.apps : undefined;
    if (opts.base) p.base = opts.base;
    p.about ??= template.about;
    if (!p.apps) delete p.apps;
    return { profiles: [p] };
  }

  const st = template.setup;
  if (!st) return { profiles: [] };
  const made = new Map<string, Profile>();
  const build = (id: string) => {
    const t = getTemplate(id);
    if (!t?.profile) return undefined;
    const p = instantiate(t, { backlight: config.backlight, profile: [...(config.profile ?? []), ...made.values()] }).profiles[0];
    made.set(id, p);
    return p;
  };
  const profiles = st.profiles.map(build).filter((p): p is Profile => !!p);
  const fallback = st.fallback ? build(st.fallback) : undefined;
  const setupNames = (config.setup ?? []).map((s) => s.name);
  const setup: Setup = {
    name: uniqueName(setupNames, opts.name?.trim() || st.name),
    mode: st.mode,
    profiles: profiles.map((p) => p.name),
    ...(fallback && st.mode !== 'manual' ? { fallback: fallback.name } : {}),
    ...(st.color ? { color: st.color } : {}),
    ...(st.wrap ? { wrap: true } : {}),
    ...(st.show_on_dial ? { show_on_dial: true } : {}),
  };
  return { profiles: [...profiles, ...(fallback ? [fallback] : [])], setup };
}

/** What a template draws in its preview: a profile as is, a control template as a bare profile, a setup as its first profile. */
export function previewOf(t: Template): Profile | undefined {
  if (t.kind === 'profile') return t.profile;
  if (t.kind === 'control') return { name: t.name, ...t.controls } as Profile;
  const first = t.setup?.profiles[0] ?? t.setup?.fallback;
  return first ? getTemplate(first)?.profile : undefined;
}

/** Where the library's files live, for "View source" and "How to submit". */
export const LIBRARY_URL = 'https://github.com/hoxton314/openmasterhub/blob/main/library';

/**
 * A template's commands with the control that runs each ("Key 3 · press", "Dial · cw"); a setup
 * lists those of its profiles.
 */
export function commandList(t: Template): { where: string; cmd: string }[] {
  if (t.setup) {
    const ids = [...new Set([...t.setup.profiles, ...(t.setup.fallback ? [t.setup.fallback] : [])])];
    return ids.flatMap((id) => {
      const p = getTemplate(id);
      return p ? commandList(p).map((c) => ({ where: `${p.name} · ${c.where}`, cmd: c.cmd })) : [];
    });
  }
  const out: { where: string; cmd: string }[] = [];
  const triggers = (label: string, control: unknown) => {
    if (!control || typeof control !== 'object') return;
    for (const [k, v] of Object.entries(control)) {
      const cmd = v && typeof v === 'object' ? (v as { cmd?: unknown }).cmd : undefined;
      if (typeof cmd === 'string') out.push({ where: `${label} · ${k.replace('_', ' ')}`, cmd });
    }
  };
  const src: Partial<Profile> = t.profile ?? t.controls ?? {};
  const pages = [...(src.page ?? []), ...(src.folder ?? [])];
  for (const pg of pages) for (const k of pg.key ?? []) triggers(pages.length > 1 ? `${pg.name} · Key ${k.index + 1}` : `Key ${k.index + 1}`, k);
  triggers('Dial', src.dial);
  for (const k of src.knob ?? []) triggers(`Knob ${k.index + 1}`, k);
  for (const f of src.fader ?? []) triggers(`Fader ${f.index + 1}`, f);
  for (const r of src.roller ?? []) triggers(`${r.side === 'left' ? 'Left' : 'Right'} roller`, r);
  const seen = new Set(out.map((c) => c.cmd));
  for (const cmd of commandsOf(t)) if (!seen.has(cmd)) out.push({ where: 'Other', cmd });
  return out;
}

/** Merge a control template's controls into a profile: a dial or a knob/fader/roller replaces the one at the same index or side. */
export function applyControls(profile: Profile, fragment: ControlsFragment): void {
  const f = copy(fragment);
  if (f.dial) profile.dial = f.dial;
  if (f.knob) profile.knob = [...(profile.knob ?? []).filter((k) => !f.knob!.some((n) => n.index === k.index)), ...f.knob].sort((a, b) => a.index - b.index);
  if (f.fader) profile.fader = [...(profile.fader ?? []).filter((k) => !f.fader!.some((n) => n.index === k.index)), ...f.fader].sort((a, b) => a.index - b.index);
  if (f.roller) profile.roller = [...(profile.roller ?? []).filter((k) => !f.roller!.some((n) => n.side === k.side)), ...f.roller];
}
