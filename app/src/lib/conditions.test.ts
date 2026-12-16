import { describe, expect, it } from 'vitest';
import { conditionKind, describeCondition, mutedMode, rulesFor, suggestCondition, zoneLabel } from './conditions';

describe('suggestCondition', () => {
  it('follows mute actions', () => {
    expect(suggestCondition({ mute: 'toggle' })).toEqual({ muted: {} });
    expect(suggestCondition({ mute: { state: 'toggle', input: 'default' } })).toEqual({ muted: { input: 'default' } });
    expect(suggestCondition({ mute: { state: 'on', app: 'discord' } })).toEqual({ muted: { app: 'discord' } });
  });
  it('follows OBS actions', () => {
    expect(suggestCondition({ obs: { mute: { input: 'Mic/Aux' } } })).toEqual({ obs: { show: 'mute', name: 'Mic/Aux' } });
    expect(suggestCondition({ obs: { scene: 'Live' } })).toEqual({ obs: { show: 'scene', name: 'Live' } });
    expect(suggestCondition({ obs: { record: 'toggle' } })).toEqual({ obs: { show: 'record' } });
    expect(suggestCondition({ homeassistant: { toggle: 'light.desk' } })).toEqual({ homeassistant: { entity: 'light.desk' } });
    expect(suggestCondition({ homeassistant: { turn_on: 'scene.movie' } })).toBeUndefined();
  });
  it('has nothing for other actions', () => {
    expect(suggestCondition({ keys: 'ctrl+c' })).toBeUndefined();
    expect(suggestCondition(undefined)).toBeUndefined();
  });
});

describe('conditions', () => {
  it('names what they watch', () => {
    expect(conditionKind({ command: 'true' })).toBe('command');
    expect(mutedMode({})).toBe('output');
    expect(mutedMode({ input: 'default' })).toBe('input');
    expect(mutedMode({ input: 'Blue Yeti' })).toBe('input_device');
    expect(describeCondition({ muted: { input: 'default' } })).toBe('While the default microphone is muted');
    expect(describeCondition({ muted: { app: 'discord' } })).toBe('While discord is muted');
    expect(describeCondition({ obs: { show: 'record' } })).toBe('While OBS records');
    expect(describeCondition({ homeassistant: { entity: 'light.desk' } })).toBe('While light.desk is on');
    expect(describeCondition({ homeassistant: { entity: 'alarm_control_panel.home', state: 'armed_away' } })).toBe('While alarm_control_panel.home is armed_away');
    expect(describeCondition({ obs: { show: 'mute', name: 'Mic/Aux' } })).toBe('While Mic/Aux is muted in OBS');
  });
  it('finds the LED rules of a zone', () => {
    const leds = {
      rule: [
        { when: { command: 'a' }, led: 'base' as const },
        { when: { command: 'b' }, led: [{ knob: 0 }, 'base' as const] },
        { when: { command: 'c' }, led: { fader: 1 } },
      ],
    };
    expect(rulesFor(leds, 'base').map((r) => r.i)).toEqual([0, 1]);
    expect(rulesFor(leds, { knob: 0 }).map((r) => r.i)).toEqual([1]);
    expect(rulesFor(leds, { knob: 1 })).toEqual([]);
    expect(zoneLabel({ fader: 1 })).toBe('Fader 2');
  });
});
