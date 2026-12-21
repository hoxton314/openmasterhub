// Action kinds for the editor: icons, availability by capability, and the forms of audio actions.

import { ArrowDownToLine, Bot, CornerUpLeft, Folder, House, Keyboard, LayoutGrid, Layers, Music, Radio, SquareTerminal, Terminal, Timer, UserRound, Volume2, VolumeX } from 'lucide-svelte';
import { hasCapability } from '../../lib/hub.svelte';
import type { Action, AudioTarget, MediaCommand, Mute, TimerCommand } from '../../lib/types';
import type { Icon } from '../ui/icon';

export type Kind = 'keys' | 'cmd' | 'volume' | 'mute' | 'media' | 'page' | 'folder' | 'back' | 'profile' | 'setup' | 'session' | 'obs' | 'timer' | 'homeassistant' | 'hoxc';

export const KINDS: { k: Kind; label: string; icon: Icon }[] = [
  { k: 'keys', label: 'Keys', icon: Keyboard },
  { k: 'cmd', label: 'Command', icon: Terminal },
  { k: 'volume', label: 'Volume', icon: Volume2 },
  { k: 'mute', label: 'Mute', icon: VolumeX },
  { k: 'media', label: 'Media', icon: Music },
  { k: 'page', label: 'Page', icon: LayoutGrid },
  { k: 'folder', label: 'Folder', icon: Folder },
  { k: 'back', label: 'Back', icon: CornerUpLeft },
  { k: 'profile', label: 'Profile', icon: UserRound },
  { k: 'setup', label: 'Setup', icon: Layers },
  { k: 'session', label: 'Claude', icon: Bot },
  { k: 'obs', label: 'OBS', icon: Radio },
  { k: 'timer', label: 'Timer', icon: Timer },
  { k: 'homeassistant', label: 'Home Assistant', icon: House },
  { k: 'hoxc', label: 'hox-commander', icon: SquareTerminal },
];

export const kindIcon = (k: Kind): Icon => KINDS.find((x) => x.k === k)?.icon ?? ArrowDownToLine;
export const kindLabel = (k: Kind) => KINDS.find((x) => x.k === k)?.label ?? '';

/** Setup, pin, OBS, media, timer, Home Assistant and hox-commander actions need a service that knows them. */
export function kindAvailable(k: Kind): boolean {
  if (k === 'obs') return hasCapability('obs');
  if (k === 'media') return hasCapability('media');
  if (k === 'timer') return hasCapability('timer');
  if (k === 'homeassistant') return hasCapability('homeassistant');
  if (k === 'hoxc') return hasCapability('hoxc');
  return k !== 'setup' || hasCapability('setup_action') || hasCapability('pin');
}

export function kindOf(a: Action | undefined): Kind | undefined {
  if (!a) return undefined;
  if ('cmd' in a) return 'cmd';
  if ('keys' in a) return 'keys';
  if ('volume' in a) return 'volume';
  if ('mute' in a) return 'mute';
  if ('page' in a) return 'page';
  if ('folder' in a) return 'folder';
  if ('back' in a) return 'back';
  if ('setup' in a || 'pin' in a) return 'setup';
  if ('session' in a || 'sessions' in a) return 'session';
  if ('obs' in a) return 'obs';
  if ('media' in a) return 'media';
  if ('timer' in a) return 'timer';
  if ('homeassistant' in a) return 'homeassistant';
  if ('hoxc' in a) return 'hoxc';
  return 'profile';
}

/** Same forms as `VolumeChange::parse` in masterhub-core. */
export const VOLUME = /^\s*([+-]\s*\d+|\d{1,2}|100|\{value\})\s*$/;

export type LevelMode = 'up' | 'down' | 'set' | 'follow';

export function levelMode(level: string): LevelMode {
  const l = level.replace(/\s/g, '');
  if (l === '{value}') return 'follow';
  if (l.startsWith('+')) return 'up';
  if (l.startsWith('-')) return 'down';
  return 'set';
}
export const levelNumber = (level: string): number => Math.abs(parseInt(level.replace(/[\s+]/g, ''), 10)) || 0;
export function buildLevel(mode: LevelMode, n: number): string {
  const v = Math.max(0, Math.min(100, Math.round(n)));
  return mode === 'follow' ? '{value}' : mode === 'up' ? `+${v}` : mode === 'down' ? `-${v}` : String(v);
}

export interface AudioParts {
  level?: string;
  state?: Mute;
  target: AudioTarget;
}

export function audioParts(a: Action | undefined): AudioParts {
  const pick = (t: AudioTarget): AudioTarget => ({
    ...(t.output !== undefined ? { output: t.output } : {}),
    ...(t.input !== undefined ? { input: t.input } : {}),
    ...(t.app !== undefined ? { app: t.app } : {}),
    ...(t.group !== undefined ? { group: t.group } : {}),
  });
  if (a && 'volume' in a) return typeof a.volume === 'string' ? { level: a.volume, target: {} } : { level: a.volume.level, target: pick(a.volume) };
  if (a && 'mute' in a) return typeof a.mute === 'string' ? { state: a.mute, target: {} } : { state: a.mute.state, target: pick(a.mute) };
  return { target: {} };
}

const hasTarget = (t: AudioTarget) => Object.keys(t).length > 0;
export const buildVolume = (level: string, t: AudioTarget): Action => ({ volume: hasTarget(t) ? { level, ...t } : level });
export const buildMute = (state: Mute, t: AudioTarget): Action => ({ mute: hasTarget(t) ? { state, ...t } : state });

export type TargetMode = 'default' | 'device' | 'app' | 'group';

export function targetMode(t: AudioTarget): TargetMode {
  if (t.app !== undefined) return 'app';
  if (t.group !== undefined) return 'group';
  if (t.input !== undefined) return 'device';
  if (t.output !== undefined && t.output !== 'default') return 'device';
  return 'default';
}

/** A `media` action's command and player (`undefined`: the one playing). */
export function mediaParts(a: Action | undefined): { command: MediaCommand; player?: string } {
  if (!a || !('media' in a)) return { command: 'playpause' };
  return typeof a.media === 'string' ? { command: a.media } : a.media;
}

/** The short form without a player, as the service writes it. */
export const buildMedia = (command: MediaCommand, player?: string): Action => ({ media: player?.trim() ? { command, player: player.trim() } : command });

/** A `timer` action's command and timer name (`undefined`: the unnamed one). */
export function timerParts(a: Action | undefined): { command: TimerCommand; name?: string } {
  if (!a || !('timer' in a)) return { command: 'toggle' };
  return typeof a.timer === 'string' ? { command: a.timer } : a.timer;
}

/** The short form without a name, as the service writes it. */
export const buildTimer = (command: TimerCommand, name?: string): Action => ({ timer: name?.trim() ? { command, name: name.trim() } : command });
