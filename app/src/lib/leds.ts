import type { LedBrightness, LedModule, Leds } from './types';

/** The brightness of one LED module, undefined when nothing sets it. */
export function brightnessOf(b: Leds['brightness'], module: LedModule): number | undefined {
  return typeof b === 'number' ? b : b?.[module];
}

/** `b` with one module's brightness changed; a single level becomes per-module levels. */
export function withBrightness(b: Leds['brightness'], module: LedModule, level: number): LedBrightness {
  const per: LedBrightness = typeof b === 'number' ? { base: b, knob: b, fader: b } : { ...b };
  per[module] = level;
  return per;
}
