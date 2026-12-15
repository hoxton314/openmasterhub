// Home Assistant actions, widgets and conditions (capability `homeassistant`): the operations,
// their defaults, summaries and entity search.

import type { HaAction, HaEntity } from './types';

export type HaOp = 'toggle' | 'turn_on' | 'turn_off' | 'brightness' | 'volume' | 'position' | 'stop' | 'call';

export const HA_OPS: { op: HaOp; label: string }[] = [
  { op: 'toggle', label: 'Toggle an entity' },
  { op: 'turn_on', label: 'Turn on, run a scene or script' },
  { op: 'turn_off', label: 'Turn off' },
  { op: 'brightness', label: 'Light brightness' },
  { op: 'volume', label: 'Media player volume' },
  { op: 'position', label: 'Cover position (blinds, shades)' },
  { op: 'stop', label: 'Stop a cover' },
  { op: 'call', label: 'Call any service' },
];

/** The domains an operation's entity picker offers first; none = every entity. */
export const HA_DOMAINS: Partial<Record<HaOp, string[]>> = {
  toggle: ['light', 'switch', 'fan', 'input_boolean', 'cover', 'media_player', 'automation', 'climate', 'humidifier', 'siren'],
  turn_on: ['scene', 'script', 'light', 'switch', 'fan', 'input_boolean', 'media_player', 'automation', 'climate', 'humidifier', 'siren'],
  turn_off: ['light', 'switch', 'fan', 'input_boolean', 'media_player', 'automation', 'climate', 'humidifier', 'siren'],
  brightness: ['light'],
  volume: ['media_player'],
  position: ['cover'],
  stop: ['cover'],
};

export const haOp = (a: HaAction): HaOp => Object.keys(a)[0] as HaOp;

/** The entity an action targets, if any. */
export function haEntity(a: HaAction): string | undefined {
  if ('toggle' in a) return a.toggle;
  if ('turn_on' in a) return a.turn_on;
  if ('turn_off' in a) return a.turn_off;
  if ('brightness' in a) return a.brightness.entity;
  if ('volume' in a) return a.volume.entity;
  if ('position' in a) return a.position.entity;
  if ('stop' in a) return a.stop;
  return a.call.entity;
}

/** A fresh action for an operation, keeping `entity` where it fits; `level` is the default
 * step (`{value}` on faders). */
export function haInitial(op: HaOp, entity = '', level = '+10'): HaAction {
  const fits = (domains?: string[]) => (!domains || domains.includes(entity.split('.')[0]) ? entity : '');
  const e = fits(HA_DOMAINS[op]);
  switch (op) {
    case 'toggle': return { toggle: e };
    case 'turn_on': return { turn_on: e };
    case 'turn_off': return { turn_off: e };
    case 'brightness': return { brightness: { entity: e, level } };
    case 'volume': return { volume: { entity: e, level } };
    case 'position': return { position: { entity: e, level } };
    case 'stop': return { stop: e };
    case 'call': return { call: { service: '', ...(entity ? { entity } : {}) } };
  }
}

/** Entity ids and services: `domain.object_id`. */
export const isHaId = (s: string): boolean => /^[a-z0-9_]+\.[a-z0-9_]+$/i.test(s.trim());

/** Whether an action is complete enough to save (its ids look like ids). */
export function haComplete(a: HaAction): boolean {
  if ('call' in a) return isHaId(a.call.service) && (!a.call.entity || isHaId(a.call.entity));
  return isHaId(haEntity(a) ?? '');
}

function levelText(level: string, what: string): string {
  const l = level.replace(/\s/g, '');
  if (l === '{value}') return `${what}: follow the fader`;
  return /^[+-]/.test(l) ? `${what} ${l}%` : `${what}: set to ${l}%`;
}

/** "Home Assistant: toggle light.desk", for summaries. */
export function describeHa(a: HaAction): string {
  const text = ((): string => {
    if ('toggle' in a) return `toggle ${a.toggle}`;
    if ('turn_on' in a) {
      const d = a.turn_on.split('.')[0];
      return `${d === 'scene' ? 'activate' : d === 'script' ? 'run' : 'turn on'} ${a.turn_on}`;
    }
    if ('turn_off' in a) return `turn off ${a.turn_off}`;
    if ('brightness' in a) return levelText(a.brightness.level, `${a.brightness.entity} brightness`);
    if ('volume' in a) return levelText(a.volume.level, `${a.volume.entity} volume`);
    if ('position' in a) {
      const l = a.position.level.replace(/\s/g, '');
      if (l === '+100' || l === '100') return `open ${a.position.entity}`;
      if (l === '-100' || l === '0') return `close ${a.position.entity}`;
      return levelText(a.position.level, `${a.position.entity} position`);
    }
    if ('stop' in a) return `stop ${a.stop}`;
    return a.call.entity ? `${a.call.service} on ${a.call.entity}` : a.call.service;
  })();
  return `Home Assistant: ${text}`;
}

/** A word or two under a knob or roller: the entity's object id, or the service. */
export function shortHa(a: HaAction): string {
  const e = haEntity(a);
  if (e) return e.split('.')[1] ?? e;
  return 'call' in a ? (a.call.service.split('.')[1] ?? a.call.service) : 'Home';
}

/** Entities matching `query` (in the id or the friendly name), those of `domains` first, at most
 * `limit`. An empty query lists `domains` only, or nothing when there are none. */
export function searchEntities(entities: HaEntity[], query: string, domains: string[] | undefined, limit = 12): HaEntity[] {
  const q = query.trim().toLowerCase();
  const inDomain = (e: HaEntity) => !domains || domains.includes(e.id.split('.')[0]);
  const hit = (e: HaEntity) => !q || e.id.toLowerCase().includes(q) || (e.name ?? '').toLowerCase().includes(q);
  if (!q && !domains) return [];
  const first = entities.filter((e) => inDomain(e) && hit(e));
  const rest = q ? entities.filter((e) => !inDomain(e) && hit(e)) : [];
  return [...first, ...rest].slice(0, limit);
}

/** What text typed into an entity field means: `''` for blank, the entity whose id or name it
 * is exactly, the only entity it matches, or a full id as typed when nothing is loaded that
 * matches (Home Assistant offline). `undefined`: no single entity, so nothing to save yet. */
export function resolveEntity(entities: HaEntity[], text: string, domains?: string[]): string | undefined {
  const t = text.trim();
  if (!t) return '';
  const lower = t.toLowerCase();
  const exact = entities.find((e) => e.id.toLowerCase() === lower || (e.name ?? '').toLowerCase() === lower);
  if (exact) return exact.id;
  const found = searchEntities(entities, t, domains, 2);
  if (found.length === 1) return found[0].id;
  if (isHaId(t) && !found.length) return t;
  return undefined;
}

/** Parse the JSON of a `call`'s data: an object, `undefined` for blank, or an error message. */
export function parseData(text: string): { data?: Record<string, unknown>; error?: string } {
  if (!text.trim()) return {};
  try {
    const v = JSON.parse(text);
    if (v === null || typeof v !== 'object' || Array.isArray(v)) return { error: 'Service data must be a JSON object, like {"transition": 2}' };
    return Object.keys(v).length ? { data: v } : {};
  } catch (e) {
    return { error: `Not valid JSON: ${(e as Error).message}` };
  }
}
