import { describe, expect, it } from 'vitest';
import { backlightOf, brightnessOf, brightnessOwner, withBacklight, withBrightness } from './leds';
import type { Config } from './types';

describe('LED brightness', () => {
  it('reads a single level for every module', () => {
    expect(brightnessOf(60, 'knob')).toBe(60);
    expect(brightnessOf(60, 'knob', 2)).toBe(60);
    expect(brightnessOf({ base: 80 }, 'knob')).toBeUndefined();
    expect(brightnessOf(undefined, 'base')).toBeUndefined();
  });
  it('reads per-LED levels', () => {
    const b = { knob: [100, 0, 40] };
    expect(brightnessOf(b, 'knob', 1)).toBe(0);
    expect(brightnessOf(b, 'knob')).toBeUndefined();
    expect(brightnessOf({ knob: [30, 30, 30] }, 'knob')).toBe(30);
  });
  it('changes only one module', () => {
    expect(withBrightness(60, 'knob', 0)).toEqual({ base: 60, knob: 0, fader: 60 });
    expect(withBrightness({ base: 80 }, 'fader', 0)).toEqual({ base: 80, fader: 0 });
    expect(withBrightness(undefined, 'base', 50)).toEqual({ base: 50 });
    expect(withBrightness({ knob: [1, 2, 3] }, 'knob', 50)).toEqual({ knob: 50 });
  });
  it('changes only one LED', () => {
    expect(withBrightness(60, 'knob', 0, 1)).toEqual({ base: 60, knob: [60, 0, 60], fader: 60 });
    expect(withBrightness(undefined, 'fader', 20, 4)).toEqual({ fader: [100, 100, 100, 100, 20] });
    expect(withBrightness({ knob: [100, 0, 100] }, 'knob', 100, 1)).toEqual({ knob: 100 });
  });
});

describe('brightness owner', () => {
  const c: Config = {
    leds: { brightness: { knob: 50 } },
    profile: [
      { name: 'Default', leds: { base: '#ff0000', brightness: 1 } },
      { name: 'Game', base: 'Default' },
      { name: 'Music', leds: { brightness: { fader: 20 } } },
      { name: 'Loop', base: 'Loop' },
    ],
  } as Config;
  it('finds the profile or base that overrides a module', () => {
    expect(brightnessOwner(c, 'Default', 'knob')).toBe('Default');
    expect(brightnessOwner(c, 'Game', 'knob')).toBe('Default');
    expect(brightnessOwner(c, 'Music', 'fader')).toBe('Music');
  });
  it('falls back to the global LEDs', () => {
    expect(brightnessOwner(c, 'Music', 'knob')).toBeUndefined();
    expect(brightnessOwner(c, 'Loop', 'knob')).toBeUndefined();
    expect(brightnessOwner(c, undefined, 'knob')).toBeUndefined();
  });
});

describe('backlight', () => {
  it('reads one level or one per screen', () => {
    expect(backlightOf(55, 'dial')).toBe(55);
    expect(backlightOf({ dial: 10 }, 'keypad')).toBe(80);
    expect(backlightOf({ dial: 10 }, 'dial')).toBe(10);
  });
  it('splits and joins', () => {
    expect(withBacklight(80, 'dial', 20)).toEqual({ keypad: 80, dial: 20 });
    expect(withBacklight({ keypad: 80, dial: 20 }, 'dial', 80)).toBe(80);
  });
});
