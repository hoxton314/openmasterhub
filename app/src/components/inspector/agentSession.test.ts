import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import { hasPressBinding, reservesPress, updateSession, type SessionControl } from '../../lib/agentSession';
import type { AgentSessionWidget } from '../../lib/types';
import AgentSessionEditor from './AgentSessionEditor.svelte';
import { hub } from '../../lib/hub.svelte';
import FaceEditor from './FaceEditor.svelte';

const initial: AgentSessionWidget = { kind: 'agent_session' };
const navigating = { ...initial, navigate: true };

function editor(control: SessionControl = {}, round = false, widget = initial) {
  return render(AgentSessionEditor, { props: { widget, control, round, onchange: () => {} } }).body;
}

describe('Agent session', () => {
  it('gates the new widget independently of Claude sessions', () => {
    const original = hub.capabilities;
    const face = (widget: AgentSessionWidget | { kind: 'claude_session' }) =>
      render(FaceEditor, { props: { face: { widget }, onchange: () => {} } }).body;
    try {
      hub.capabilities = [];
      expect(face({ kind: 'claude_session' })).not.toContain('Agent session');
      expect(face(initial)).toContain('Agent sessions need a newer service');
      expect(face(initial)).not.toContain('All providers');
      hub.capabilities = ['session_sources_v1'];
      expect(face({ kind: 'claude_session' })).toContain('Agent session');
      expect(face(initial)).toContain('All providers');
      expect(face(initial)).not.toContain('All projects');
      hub.capabilities = ['session_sources_v1', 'session_sources_v2'];
      expect(face(initial)).not.toContain('All projects');
      hub.capabilities = ['session_sources_v1', 'session_project_filter'];
      expect(face(initial)).toContain('All projects');
      const scoped = updateSession(initial, { project_id: ' sample ' });
      expect(scoped.project_id).toBe('sample');
      expect(updateSession(scoped, { project_id: ' ' })).toEqual(initial);
    } finally {
      hub.capabilities = original;
    }
  });

  it('shows the first session across providers and instances without reserving presses by default', () => {
    const html = editor();
    expect(html).toContain('All providers');
    expect(html).toContain('All instances');
    expect(html).toContain('value="1"');
    expect(html).toContain('aria-checked="false"');
    expect(html).not.toContain('Turn the dial');
    expect(reservesPress({ widget: initial })).toBe(false);
  });

  it('keeps independent filters and omits defaults when reset', () => {
    const filtered = updateSession(initial, { provider: ' test ', instance: ' dev ', view: 'recent', slot: 2, navigate: true });
    expect(filtered).toEqual({ ...navigating, provider: 'test', instance: 'dev', view: 'recent', slot: 2 });
    const attention = updateSession(filtered, { provider: ' ', view: 'attention' });
    expect(attention).toEqual({ ...navigating, instance: 'dev', view: 'attention', slot: 2 });
    expect(updateSession(attention, { instance: '', view: 'all', slot: 0, navigate: false })).toStrictEqual(initial);
  });

  it.each(['press', 'release', 'long_press'] as const)('blocks navigation while %s is bound', (binding) => {
    const control = { [binding]: { keys: 'A' } };
    expect(hasPressBinding(control)).toBe(true);
    expect(editor(control)).toMatch(/<button[^>]*role="switch"[^>]*disabled/);
    expect(editor(control, true)).toMatch(/<button[^>]*role="switch"[^>]*disabled/);
    expect(editor(control, true, navigating)).not.toMatch(/<button[^>]*role="switch"[^>]*disabled/);
  });

  it('reserves press bindings on either look', () => {
    expect(reservesPress({ widget: navigating })).toBe(true);
    expect(reservesPress({ widget: initial, active: { widget: navigating } })).toBe(true);
    expect(reservesPress({ widget: { kind: 'claude_session' } })).toBe(false);
  });

  it('explains scrolling while leaving turn actions independent of navigation', () => {
    expect(editor({}, true)).toContain('Turn the dial');
    for (const control of [{ cw: { keys: 'A' } }, { ccw: { keys: 'B' } }]) {
      expect(hasPressBinding(control)).toBe(false);
      expect(editor(control, true)).toContain('Clear both turn actions');
    }
  });
});
