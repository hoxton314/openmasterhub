// `when` conditions of key and dial faces and LED rules (capability `conditions`).

import type { Action, AudioTarget, Condition, LedRule, LedZone, Leds, ObsShow } from './types';

export type ConditionKind = 'muted' | 'obs' | 'homeassistant' | 'command';

export const conditionKind = (c: Condition): ConditionKind => Object.keys(c)[0] as ConditionKind;

/** What audio target a mute condition watches, as one choice of the editor. */
export type MutedMode = 'output' | 'input' | 'output_device' | 'input_device' | 'app' | 'group';

export function mutedMode(t: AudioTarget): MutedMode {
  if (t.app !== undefined) return 'app';
  if (t.group !== undefined) return 'group';
  // An empty name is a device not named yet.
  if (t.input !== undefined) return t.input === 'default' ? 'input' : 'input_device';
  if (t.output !== undefined && t.output !== 'default') return 'output_device';
  return 'output';
}

/** The condition that fits a key's action: its mute target, the OBS state it switches, or the
 * Home Assistant entity it turns on and off. */
export function suggestCondition(a: Action | undefined): Condition | undefined {
  if (!a) return undefined;
  if ('mute' in a) {
    const m = a.mute;
    if (typeof m === 'string') return { muted: {} };
    const { state: _state, ...target } = m;
    return { muted: target };
  }
  if ('obs' in a) {
    const o = a.obs;
    if ('mute' in o) return { obs: { show: 'mute', name: o.mute.input } };
    if ('scene' in o) return { obs: { show: 'scene', name: o.scene } };
    for (const show of ['record', 'stream', 'replay', 'virtualcam'] as ObsShow[]) if (show in o) return { obs: { show } };
  }
  if ('homeassistant' in a) {
    const h = a.homeassistant;
    const entity = 'toggle' in h ? h.toggle : 'turn_on' in h ? h.turn_on : 'turn_off' in h ? h.turn_off : 'brightness' in h ? h.brightness.entity : 'position' in h ? h.position.entity : 'stop' in h ? h.stop : undefined;
    if (entity && !/^(scene|script)\./.test(entity)) return { homeassistant: { entity } };
  }
  return undefined;
}

function targetName(t: AudioTarget): string {
  switch (mutedMode(t)) {
    case 'output':
      return 'the default output';
    case 'input':
      return 'the default microphone';
    case 'output_device':
      return t.output || 'an output';
    case 'input_device':
      return t.input || 'a microphone';
    case 'app':
      return t.app || 'an app';
    case 'group':
      return `group ${t.group}`;
  }
}

const OBS_ON: Record<ObsShow, string> = {
  scene: 'scene is live',
  record: 'OBS records',
  stream: 'OBS is live',
  replay: 'the replay buffer runs',
  virtualcam: 'the virtual camera is on',
  mute: 'is muted in OBS',
};

/** One line: "While the default microphone is muted". */
export function describeCondition(c: Condition): string {
  if ('muted' in c) return `While ${targetName(c.muted)} is muted`;
  if ('obs' in c) {
    const { show, name } = c.obs;
    if (show === 'scene') return name ? `While scene ${name} is live` : 'While any scene is live';
    if (show === 'mute') return `While ${name || 'an input'} ${OBS_ON.mute}`;
    return `While ${OBS_ON[show]}`;
  }
  if ('homeassistant' in c) {
    const { entity, state } = c.homeassistant;
    return state ? `While ${entity || 'an entity'} is ${state}` : `While ${entity || 'an entity'} is on`;
  }
  return `While \`${c.command}\` succeeds`;
}

export const sameZone = (a: LedZone, b: LedZone): boolean => JSON.stringify(a) === JSON.stringify(b);

export const zonesOf = (r: LedRule): LedZone[] => (Array.isArray(r.led) ? r.led : [r.led]);

export function zoneLabel(z: LedZone): string {
  if (z === 'base') return 'Base';
  return 'knob' in z ? `Knob ${z.knob + 1}` : `Fader ${z.fader + 1}`;
}

/** The rules that change `zone`, with their index in `leds.rule`. */
export function rulesFor(leds: Leds | undefined, zone: LedZone): { rule: LedRule; i: number }[] {
  return (leds?.rule ?? []).map((rule, i) => ({ rule, i })).filter(({ rule }) => zonesOf(rule).some((z) => sameZone(z, zone)));
}
