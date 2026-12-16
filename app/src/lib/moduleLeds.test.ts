import { expect, it, vi } from 'vitest';
import { hub, moduleLeds } from './hub.svelte';
import { ownLights } from './moduleLeds';

it('keeps the mute colour inherited when a knob gets its own lights', () => {
  vi.useFakeTimers();
  const original = hub.config;
  try {
    hub.config = { backlight: original.backlight, leds: { knob: '#112233', knob_mute_red: true, knob_mute_color: '#cc0000' }, profile: [{ name: 'Desk' }] };
    ownLights('K1', 'knob');
    expect(moduleLeds('K1')?.leds.knob).toEqual(['#112233', '#112233', '#112233']);
    expect(moduleLeds('K1')?.leds.knob_mute_color).toBeUndefined();
  } finally {
    hub.config = original;
    vi.useRealTimers();
  }
});
