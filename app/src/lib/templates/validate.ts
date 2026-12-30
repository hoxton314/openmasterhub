// Checks a library template: the rules a pull request must pass (run over `library/templates/` by
// the tests) and the ones a synced template must pass before the app shows it.

import { hasIcon } from '../icons';
import { fits } from '../merge';
import type { KeyConfig } from '../types';
import type { Template } from './index';

const KINDS = ['profile', 'setup', 'control'];
const MODULES = ['base', 'keypad', 'fader', 'knob', 'roller', 'dial'];
const BODY: Record<string, string> = { profile: 'profile', setup: 'setup', control: 'controls' };
const KNOWN = new Set(['id', 'kind', 'name', 'about', 'category', 'needs', 'author', 'version', 'tags', 'min_app', 'profile', 'setup', 'controls']);
const VERSION = /^\d+\.\d+\.\d+$/;
/** Largest template the app accepts, as JSON text. */
export const MAX_BYTES = 64 * 1024;

const text = (v: unknown, max: number): v is string => typeof v === 'string' && v.trim().length > 0 && v.length <= max;
const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);

/** Problems with one template, as sentences; empty when it is fine. */
export function validateTemplate(t: unknown): string[] {
  if (!object(t)) return ['is not an object'];
  const e: string[] = [];
  if (typeof t.id !== 'string' || !/^[a-z0-9][a-z0-9-]{1,47}$/.test(t.id)) e.push('id: 2 to 48 of a-z, 0-9 and "-"');
  if (!KINDS.includes(t.kind as string)) e.push(`kind: one of ${KINDS.join(', ')}`);
  if (!text(t.name, 40)) e.push('name: 1 to 40 characters');
  if (!text(t.about, 120)) e.push('about: 1 to 120 characters');
  if (!text(t.category, 24)) e.push('category: 1 to 24 characters');
  if (!Array.isArray(t.needs) || t.needs.some((n) => !MODULES.includes(n as string))) e.push(`needs: a list of ${MODULES.join(', ')}`);
  if (!VERSION.test(String(t.version))) e.push('version: like 1.0.0');
  if (t.min_app !== undefined && !VERSION.test(String(t.min_app))) e.push('min_app: like 2.1.0');
  if (t.tags !== undefined && (!Array.isArray(t.tags) || t.tags.length > 8 || t.tags.some((x) => !text(x, 24)))) e.push('tags: up to 8 short words');

  const a = t.author;
  if (!object(a) || !text(a.name, 40)) e.push('author.name: required');
  else {
    if (a.github !== undefined && (typeof a.github !== 'string' || !/^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/.test(a.github))) e.push('author.github: a GitHub login, without @');
    if (a.url !== undefined && (typeof a.url !== 'string' || !/^https:\/\/\S+$/.test(a.url) || a.url.length > 200)) e.push('author.url: an https:// address');
    const h = a.handle;
    if (h !== undefined && (!object(h) || !text(h.service, 20) || !text(h.name, 40) || Object.keys(h).length !== 2)) e.push('author.handle: { "service": "Discord", "name": "your nickname" }');
    for (const k of Object.keys(a)) if (!['name', 'github', 'url', 'handle'].includes(k)) e.push(`author.${k}: unknown field`);
  }

  for (const k of Object.keys(t)) if (!KNOWN.has(k)) e.push(`${k}: unknown field`);
  const body = BODY[t.kind as string];
  if (body) {
    if (!object(t[body])) e.push(`${body}: required for kind "${t.kind}"`);
    for (const other of Object.values(BODY)) if (other !== body && t[other] !== undefined) e.push(`${other}: not allowed for kind "${t.kind}"`);
  }
  if (t.kind === 'profile' && object(t.profile) && !text(t.profile.name, 40)) e.push('profile.name: required');
  if (t.kind === 'setup' && object(t.setup)) {
    const s = t.setup;
    if (!text(s.name, 40)) e.push('setup.name: required');
    if (!['follow', 'manual', 'hybrid'].includes(s.mode as string)) e.push('setup.mode: follow, manual or hybrid');
    if (!Array.isArray(s.profiles) || s.profiles.some((p) => typeof p !== 'string')) e.push('setup.profiles: a list of profile template ids');
  }

  // Artwork never travels with a template, and keys are the keypad's 5×3.
  const walk = (v: unknown, path: string) => {
    if (Array.isArray(v)) return v.forEach((x, i) => walk(x, `${path}[${i}]`));
    if (!object(v)) return;
    for (const [k, x] of Object.entries(v)) {
      if (k === 'image') e.push(`${path}.image: images are not allowed in templates`);
      if (k === 'icon' && !(typeof x === 'string' && hasIcon(x))) e.push(`${path}.icon: not a built-in icon`);
      if (k === 'key' && Array.isArray(x)) {
        for (const key of x) if (!object(key) || !Number.isInteger(key.index) || (key.index as number) < 0 || (key.index as number) > 14) e.push(`${path}.key: index must be 0 to 14`);
          else if (key.span !== undefined) {
            const s = key.span;
            if (!Array.isArray(s) || s.length !== 2 || !s.every(Number.isInteger) || !fits(x.filter(object) as unknown as KeyConfig[], key.index as number, s as [number, number]))
              e.push(`${path}.key: span must be [columns, rows] on the keypad, off other merged keys`);
          }
      }
      walk(x, `${path}.${k}`);
    }
  };
  walk(t[body ?? ''], body ?? '');
  if (JSON.stringify(t).length > MAX_BYTES) e.push(`larger than ${MAX_BYTES / 1024} KB`);
  return e;
}

/** Problems across the whole set: repeated ids and setups that name a missing profile template. */
export function validateLibrary(list: Template[]): string[] {
  const e: string[] = [];
  const seen = new Set<string>();
  for (const t of list) {
    if (seen.has(t.id)) e.push(`${t.id}: id used twice`);
    seen.add(t.id);
  }
  const profiles = new Set(list.filter((t) => t.kind === 'profile').map((t) => t.id));
  for (const t of list) {
    if (t.kind !== 'setup' || !t.setup) continue;
    for (const p of [...(t.setup.profiles ?? []), ...(t.setup.fallback ? [t.setup.fallback] : [])]) if (!profiles.has(p)) e.push(`${t.id}: no profile template "${p}"`);
  }
  return e;
}

/** Is app version `have` at least `need`? (`2.1.0-beta.3` counts as `2.1.0`.) */
export function atLeast(have: string, need: string): boolean {
  const n = (v: string) => v.split('-')[0].split('.').map((x) => parseInt(x, 10) || 0);
  const [a, b] = [n(have), n(need)];
  for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  return true;
}

/**
 * The usable templates of a synced index (`{ schema: 1, templates: [...] }`): invalid ones and
 * those that need a newer app are dropped, as are setups left without their profiles.
 */
export function readIndex(index: unknown, appVersion: string): Template[] {
  if (!object(index) || index.schema !== 1 || !Array.isArray(index.templates)) throw new Error('not a library index this app understands');
  const ok = (index.templates as Template[]).filter((t) => !validateTemplate(t).length && atLeast(appVersion, t.min_app ?? '0.0.0'));
  const ids = new Set<string>();
  const unique = ok.filter((t) => !ids.has(t.id) && ids.add(t.id));
  const profiles = new Set(unique.filter((t) => t.kind === 'profile').map((t) => t.id));
  return unique.filter((t) => t.kind !== 'setup' || [...t.setup!.profiles, ...(t.setup!.fallback ? [t.setup!.fallback] : [])].every((p) => profiles.has(p)));
}
