import type { AgentSessionWidget, DialConfig, Face, FaceState } from './types';

export type SessionControl = Face & Pick<DialConfig, 'press' | 'release' | 'long_press' | 'cw' | 'ccw'>;

export function hasPressBinding(control: SessionControl): boolean {
  return !!(control.press || control.release || control.long_press);
}

/** Both looks share the same physical press bindings. */
export function reservesPress(control?: Face & FaceState): boolean {
  return [control?.widget, control?.active?.widget].some((w) => w?.kind === 'agent_session' && w.navigate);
}

export function updateSession(widget: AgentSessionWidget, patch: Partial<Omit<AgentSessionWidget, 'kind'>>): AgentSessionWidget {
  const next = { ...widget, ...patch };
  for (const field of ['provider', 'instance', 'project_id'] as const) {
    if (!(field in patch)) continue;
    const value = patch[field]?.trim();
    if (value) next[field] = value;
    else delete next[field];
  }
  if (next.view === 'all') delete next.view;
  if (next.slot !== undefined) next.slot = Math.min(255, Math.max(0, Math.trunc(next.slot)));
  if (!next.slot) delete next.slot;
  if (!next.navigate) delete next.navigate;
  return next;
}
