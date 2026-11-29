import { describe, expect, it } from 'vitest';
import { brightnessOf, withBrightness } from './leds';

describe('LED brightness', () => {
  it('reads a single level for every module', () => {
    expect(brightnessOf(60, 'knob')).toBe(60);
    expect(brightnessOf({ base: 80 }, 'knob')).toBeUndefined();
    expect(brightnessOf(undefined, 'base')).toBeUndefined();
  });
  it('changes only one module', () => {
    expect(withBrightness(60, 'knob', 0)).toEqual({ base: 60, knob: 0, fader: 60 });
    expect(withBrightness({ base: 80 }, 'fader', 0)).toEqual({ base: 80, fader: 0 });
    expect(withBrightness(undefined, 'base', 50)).toEqual({ base: 50 });
  });
});
