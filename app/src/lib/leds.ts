import type { Backlight, Config, LedBrightness, LedModule, Leds, Screen } from './types';

/** LEDs per module. */
export const LED_COUNT: Record<LedModule, number> = { base: 1, knob: 3, fader: 5 };
const DEFAULT_BACKLIGHT = 80;

/**
 * The brightness of one LED, or of a whole module when `index` is left out (undefined when the
 * module's LEDs differ). Undefined also when nothing sets it.
 */
export function brightnessOf(b: Leds['brightness'], module: LedModule, index?: number): number | undefined {
  const v = typeof b === 'number' ? b : b?.[module];
  if (!Array.isArray(v)) return v;
  if (index !== undefined) return v[index];
  return v.length === LED_COUNT[module] && v.every((x) => x === v[0]) ? v[0] : undefined;
}

/**
 * `b` with one module's brightness (or one LED's, with `index`) changed. A single level becomes
 * per-module levels; a per-LED list whose levels end up equal collapses to one level.
 */
export function withBrightness(b: Leds['brightness'], module: LedModule, level: number, index?: number): LedBrightness {
  const per: LedBrightness = typeof b === 'number' ? { base: b, knob: b, fader: b } : { ...b };
  if (index === undefined) {
    per[module] = level;
    return per;
  }
  const cur = per[module];
  // TOML lists have no holes: LEDs nothing set yet get full brightness.
  const list = Array.from({ length: LED_COUNT[module] }, (_, k) => (Array.isArray(cur) ? cur[k] : cur) ?? 100);
  list[index] = level;
  per[module] = list.every((x) => x === list[0]) ? list[0] : list;
  return per;
}

/**
 * The profile whose LED override sets `module`'s brightness for `profile`: the profile itself or
 * the nearest of its bases (like the service), undefined when the global `[leds]` does. A single
 * level in an override sets every module.
 */
export function brightnessOwner(c: Config, profile: string | undefined, module: LedModule): string | undefined {
  const seen = new Set<string>();
  for (let name = profile; name !== undefined && !seen.has(name); ) {
    seen.add(name);
    const p = c.profile?.find((x) => x.name === name);
    if (!p) return undefined;
    const b = p.leds?.brightness;
    if (typeof b === 'number' || (b && b[module] !== undefined)) return name;
    name = p.base;
  }
  return undefined;
}

/** The backlight of one screen. */
export function backlightOf(b: Backlight | undefined, screen: Screen): number {
  return typeof b === 'number' ? b : (b?.[screen] ?? DEFAULT_BACKLIGHT);
}

/** `b` with one screen's backlight changed; equal levels collapse to one. */
export function withBacklight(b: Backlight | undefined, screen: Screen, level: number): Backlight {
  const per = { keypad: backlightOf(b, 'keypad'), dial: backlightOf(b, 'dial'), [screen]: level };
  return per.keypad === per.dial ? level : per;
}
