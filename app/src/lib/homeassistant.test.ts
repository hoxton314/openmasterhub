import { describe, expect, it } from 'vitest';
import { describeHa, haComplete, haEntity, haInitial, haOp, HA_OPS, parseData, resolveEntity, searchEntities, shortHa } from './homeassistant';
import type { HaEntity } from './types';

describe('describeHa', () => {
  it('summarises each operation', () => {
    expect(describeHa({ toggle: 'light.desk' })).toBe('Home Assistant: toggle light.desk');
    expect(describeHa({ turn_on: 'scene.movie' })).toBe('Home Assistant: activate scene.movie');
    expect(describeHa({ turn_on: 'script.goodnight' })).toBe('Home Assistant: run script.goodnight');
    expect(describeHa({ turn_on: 'switch.fan' })).toBe('Home Assistant: turn on switch.fan');
    expect(describeHa({ turn_off: 'light.desk' })).toBe('Home Assistant: turn off light.desk');
    expect(describeHa({ brightness: { entity: 'light.desk', level: '+10' } })).toBe('Home Assistant: light.desk brightness +10%');
    expect(describeHa({ brightness: { entity: 'light.desk', level: '40' } })).toBe('Home Assistant: light.desk brightness: set to 40%');
    expect(describeHa({ volume: { entity: 'media_player.tv', level: '{value}' } })).toBe('Home Assistant: media_player.tv volume: follow the fader');
    expect(describeHa({ position: { entity: 'cover.blind', level: '+5' } })).toBe('Home Assistant: cover.blind position +5%');
    expect(describeHa({ position: { entity: 'cover.blind', level: '100' } })).toBe('Home Assistant: open cover.blind');
    expect(describeHa({ stop: 'cover.blind' })).toBe('Home Assistant: stop cover.blind');
    expect(describeHa({ call: { service: 'media_player.media_next_track', entity: 'media_player.tv' } })).toBe('Home Assistant: media_player.media_next_track on media_player.tv');
  });
});

describe('ha helpers', () => {
  it('round-trips every operation', () => {
    for (const { op } of HA_OPS) expect(haOp(haInitial(op))).toBe(op);
  });
  it('keeps the entity where it fits', () => {
    expect(haInitial('turn_off', 'light.desk')).toEqual({ turn_off: 'light.desk' });
    expect(haInitial('position', 'cover.blind', '{value}')).toEqual({ position: { entity: 'cover.blind', level: '{value}' } });
    expect(haInitial('stop', 'light.desk')).toEqual({ stop: '' });
    expect(haInitial('volume', 'light.desk', '{value}')).toEqual({ volume: { entity: '', level: '{value}' } });
    expect(haInitial('call', 'light.desk')).toEqual({ call: { service: '', entity: 'light.desk' } });
    expect(haEntity({ brightness: { entity: 'light.a', level: '+5' } })).toBe('light.a');
  });
  it('checks ids', () => {
    expect(haComplete({ toggle: 'light.desk' })).toBe(true);
    expect(haComplete({ toggle: 'desk' })).toBe(false);
    expect(haComplete({ call: { service: 'light.turn_on' } })).toBe(true);
    expect(haComplete({ call: { service: 'light.turn_on', entity: 'x' } })).toBe(false);
  });
  it('gives short names', () => {
    expect(shortHa({ toggle: 'light.desk' })).toBe('desk');
    expect(shortHa({ call: { service: 'notify.mobile' } })).toBe('mobile');
  });
  it('parses service data', () => {
    expect(parseData('')).toEqual({});
    expect(parseData('{"transition": 2}')).toEqual({ data: { transition: 2 } });
    expect(parseData('[1]').error).toMatch(/object/);
    expect(parseData('{').error).toMatch(/JSON/);
  });
});

describe('searchEntities', () => {
  const all: HaEntity[] = [
    { id: 'light.desk', name: 'Desk lamp', state: 'on' },
    { id: 'switch.fan', name: 'Desk fan', state: 'off' },
    { id: 'sensor.temp', name: 'Office temperature', state: '21' },
  ];
  it('puts the domains first and matches names', () => {
    expect(searchEntities(all, 'desk', ['switch']).map((e) => e.id)).toEqual(['switch.fan', 'light.desk']);
    expect(searchEntities(all, 'office', undefined).map((e) => e.id)).toEqual(['sensor.temp']);
    expect(searchEntities(all, '', ['light']).map((e) => e.id)).toEqual(['light.desk']);
    expect(searchEntities(all, '', undefined)).toEqual([]);
  });
});

describe('resolveEntity', () => {
  const all: HaEntity[] = [
    { id: 'cover.office_blind', name: 'Office blind', state: 'open' },
    { id: 'light.lamp_1', name: 'Lamp 1', state: 'off' },
    { id: 'light.lamp_10', name: 'Lamp 10', state: 'off' },
  ];
  it('takes an exact id or name, or the only match', () => {
    expect(resolveEntity(all, 'Office Blind')).toBe('cover.office_blind');
    expect(resolveEntity(all, 'lamp 1')).toBe('light.lamp_1');
    expect(resolveEntity(all, 'blind')).toBe('cover.office_blind');
    expect(resolveEntity(all, '  ')).toBe('');
  });
  it('saves nothing for ambiguous text', () => {
    expect(resolveEntity(all, 'lamp')).toBeUndefined();
    expect(resolveEntity(all, 'nothing')).toBeUndefined();
  });
  it('preserves complete ids and requires a choice for duplicate names', () => {
    const devices = [
      { id: 'cover.desk', name: 'Desk', state: 'open' },
      { id: 'light.desk_strip', name: 'Desk', state: 'on' },
    ];
    expect(resolveEntity(devices, 'Desk', ['light'])).toBeUndefined();
    expect(resolveEntity(devices, 'light.desk')).toBe('light.desk');
    devices[0].name = 'light.desk_strip';
    expect(resolveEntity(devices, 'light.desk_strip')).toBe('light.desk_strip');
  });
  it('takes a full id as typed while offline', () => {
    expect(resolveEntity([], 'cover.garage')).toBe('cover.garage');
  });
});
