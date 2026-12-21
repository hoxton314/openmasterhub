// The live widgets the service draws, for the gallery. `lhm`: on Windows the temperature
// sensors need LibreHardwareMonitor running. `cap`: shown only when the service has it.

import { Bot, BotMessageSquare, Clock, Cpu, Gauge, Gpu, House, MemoryStick, Music2, Radio, Server, SquareTerminal, Thermometer, Timer, Volume2 } from 'lucide-svelte';
import type { Capability, Widget } from '../../lib/types';
import type { Icon } from '../ui/icon';

export const WIDGETS: { kind: Widget['kind']; label: string; icon: Icon; lhm?: boolean; cap?: Capability }[] = [
  { kind: 'clock', label: 'Clock', icon: Clock },
  { kind: 'cpu_usage', label: 'CPU usage', icon: Cpu },
  { kind: 'cpu_temp', label: 'CPU temp', icon: Thermometer, lhm: true },
  { kind: 'ram_usage', label: 'RAM', icon: MemoryStick },
  { kind: 'gpu_usage', label: 'GPU usage', icon: Gpu },
  { kind: 'gpu_temp', label: 'GPU temp', icon: Thermometer, lhm: true },
  { kind: 'volume', label: 'Volume', icon: Volume2 },
  { kind: 'now_playing', label: 'Now playing', icon: Music2 },
  { kind: 'agent_session', label: 'Agent session', icon: BotMessageSquare, cap: 'session_sources_v1' },
  { kind: 'claude_session', label: 'Claude session', icon: Bot },
  { kind: 'obs', label: 'OBS', icon: Radio, cap: 'obs' },
  { kind: 'timer', label: 'Timer', icon: Timer, cap: 'timer' },
  { kind: 'homeassistant', label: 'Home Assistant', icon: House, cap: 'homeassistant' },
  { kind: 'hoxc_session', label: 'hoxc session', icon: SquareTerminal, cap: 'hoxc' },
  { kind: 'hoxc_usage', label: 'hoxc usage', icon: Gauge, cap: 'hoxc' },
  { kind: 'hoxc_machine', label: 'hoxc machine', icon: Server, cap: 'hoxc' },
];
