// OBS Studio actions and widgets (capability `obs`): the operations, their defaults and summaries.

import type { Mute, ObsAction, ObsShow } from './types';

export type ObsOp = 'scene' | 'scenes' | 'record' | 'stream' | 'replay' | 'virtualcam' | 'mute' | 'volume' | 'source' | 'hotkey';

export const OBS_OPS: { op: ObsOp; label: string }[] = [
  { op: 'scene', label: 'Switch to a scene' },
  { op: 'scenes', label: 'Next or previous scene' },
  { op: 'record', label: 'Recording' },
  { op: 'stream', label: 'Streaming' },
  { op: 'replay', label: 'Replay buffer' },
  { op: 'virtualcam', label: 'Virtual camera' },
  { op: 'mute', label: 'Mute an audio input' },
  { op: 'volume', label: 'Volume of an audio input' },
  { op: 'source', label: 'Show or hide a source' },
  { op: 'hotkey', label: 'OBS hotkey' },
];

export const OBS_SHOWS: { show: ObsShow; label: string }[] = [
  { show: 'scene', label: 'Scene' },
  { show: 'record', label: 'Recording' },
  { show: 'stream', label: 'Stream' },
  { show: 'replay', label: 'Replay buffer' },
  { show: 'virtualcam', label: 'Virtual camera' },
  { show: 'mute', label: 'Input muted' },
];

export const obsOp = (a: ObsAction): ObsOp => Object.keys(a)[0] as ObsOp;

/** A fresh action for an operation; `level` is the volume default (`{value}` on faders). */
export function obsInitial(op: ObsOp, names: { scene?: string; input?: string } = {}, level = '+2'): ObsAction {
  switch (op) {
    case 'scene': return { scene: names.scene ?? '' };
    case 'scenes': return { scenes: 'next' };
    case 'record': return { record: 'toggle' };
    case 'stream': return { stream: 'toggle' };
    case 'replay': return { replay: 'save' };
    case 'virtualcam': return { virtualcam: 'toggle' };
    case 'mute': return { mute: { input: names.input ?? '' } };
    case 'volume': return { volume: { input: names.input ?? '', level } };
    case 'source': return { source: { name: '' } };
    case 'hotkey': return { hotkey: '' };
  }
}

const VERB: Record<string, string> = { toggle: 'toggle', start: 'start', stop: 'stop' };
const quote = (s: string) => `“${s}”`;

/** "OBS: scene “Live”", "OBS: toggle recording", for summaries. */
export function describeObs(a: ObsAction): string {
  const text = ((): string => {
    if ('scene' in a) return `scene ${quote(a.scene)}`;
    if ('scenes' in a) return a.scenes === 'prev' ? 'previous scene' : 'next scene';
    if ('record' in a) return a.record === 'pause' ? 'pause or resume recording' : `${VERB[a.record]} recording`;
    if ('stream' in a) return `${VERB[a.stream]} stream`;
    if ('replay' in a) return a.replay === 'save' ? 'save replay' : `${VERB[a.replay]} replay buffer`;
    if ('virtualcam' in a) return `${VERB[a.virtualcam]} virtual camera`;
    if ('mute' in a) {
      const s = a.mute.state ?? 'toggle';
      return `${s === 'off' ? 'unmute' : 'mute'} ${a.mute.input}${s === 'toggle' ? ': toggle' : ''}`;
    }
    if ('volume' in a) {
      const l = a.volume.level.replace(/\s/g, '');
      const name = `${a.volume.input} volume`;
      if (l === '{value}') return `${name}: follow the fader`;
      return /^[+-]/.test(l) ? `${name} ${l}%` : `${name}: set to ${l}%`;
    }
    if ('source' in a) {
      const s = a.source.state ?? 'toggle';
      const verb = s === 'on' ? 'show' : s === 'off' ? 'hide' : 'show/hide';
      return `${verb} ${quote(a.source.name)}${a.source.scene ? ` in ${quote(a.source.scene)}` : ''}`;
    }
    return `hotkey ${a.hotkey}`;
  })();
  return `OBS: ${text}`;
}

/** A word or two under a knob or roller. */
export function shortObs(a: ObsAction): string {
  if ('scene' in a) return a.scene;
  if ('scenes' in a) return 'Scenes';
  if ('record' in a) return 'Record';
  if ('stream' in a) return 'Stream';
  if ('replay' in a) return 'Replay';
  if ('virtualcam' in a) return 'Virtual cam';
  if ('mute' in a) return a.mute.input;
  if ('volume' in a) return a.volume.input;
  if ('source' in a) return a.source.name;
  return 'OBS';
}

/** `toggle` is the default and left out of the config. */
export const obsState = (s: Mute): { state?: Mute } => (s === 'toggle' ? {} : { state: s });
