import { describe, expect, it } from 'vitest';
import template from '../../../library/templates/hox-commander.json';
import { describeHoxc, HOXC_MAX_TEXT, HOXC_VERBS, hoxcClean, hoxcFields, hoxcInitial, hoxcProblem, searchNames, shortHoxc, updateHoxcSession, updateHoxcUsage } from './hoxc';
import type { HoxcAction, KeyConfig } from './types';

describe('hoxc fields', () => {
  it('lists every verb the service knows once', () => {
    const verbs = HOXC_VERBS.map((v) => v.verb);
    expect(new Set(verbs).size).toBe(16);
    expect(verbs).toEqual(expect.arrayContaining(['open', 'read', 'interrupt', 'stop', 'resume', 'archive', 'allow', 'deny', 'send', 'new', 'next', 'prev', 'wake', 'switch', 'wait', 'review']));
  });

  it('takes a session only for verbs on one session', () => {
    for (const v of ['new', 'next', 'prev', 'wake', 'review'] as const) expect(hoxcFields(v).session).toBe(false);
    for (const v of ['open', 'allow', 'send', 'switch', 'wait'] as const) expect(hoxcFields(v).session).toBe(true);
    expect(hoxcFields('send')).toMatchObject({ text: 'required', project: false, machine: false, agent: false });
    expect(hoxcFields('new')).toMatchObject({ text: 'optional', project: 'required', machine: 'optional', agent: true });
    expect(hoxcFields('wake')).toMatchObject({ text: false, machine: 'required' });
  });

  it('keeps only the fields the new verb takes', () => {
    const full: HoxcAction = { do: 'new', project: 'my-project', machine: 'nas', agent: 'codex', model: 'm', text: 'hi' };
    expect(hoxcInitial('send', full)).toEqual({ do: 'send', text: 'hi' });
    expect(hoxcInitial('wake', full)).toEqual({ do: 'wake', machine: 'nas' });
    expect(hoxcInitial('allow', { do: 'send', session: 'attention', text: 'x' })).toEqual({ do: 'allow', session: 'attention' });
    expect(hoxcInitial('next', { do: 'allow', session: 'attention' })).toEqual({ do: 'next' });
  });

  it('cleans blank fields but keeps the message as typed', () => {
    expect(hoxcClean({ do: 'new', project: ' p ', machine: '', model: '  ', text: ' go on ' })).toEqual({ do: 'new', project: 'p', text: ' go on ' });
    expect(hoxcClean({ do: 'send', text: '   ' })).toEqual({ do: 'send' });
  });
});

describe('hoxcProblem', () => {
  it('accepts what masterhub-core accepts', () => {
    for (const a of [
      { do: 'open' },
      { do: 'allow', session: 'attention' },
      { do: 'send', text: 'continue' },
      { do: 'new', project: 'my-project', machine: 'workstation', agent: 'claude', model: 'x', text: 'Run the tests' },
      { do: 'wake', machine: 'nas' },
      { do: 'prev' },
    ] as HoxcAction[])
      expect(hoxcProblem(a), JSON.stringify(a)).toBeUndefined();
  });

  it('refuses missing and misplaced fields', () => {
    expect(hoxcProblem({ do: 'send' })).toMatch(/message/);
    expect(hoxcProblem({ do: 'new' })).toMatch(/project/);
    expect(hoxcProblem({ do: 'wake' })).toMatch(/machine/);
    expect(hoxcProblem({ do: 'next', session: 'attention' })).toMatch(/no session/);
    expect(hoxcProblem({ do: 'open', session: ' ' })).toMatch(/empty/);
    expect(hoxcProblem({ do: 'allow', text: 'x' })).toMatch(/no text/);
    expect(hoxcProblem({ do: 'send', text: 'x', project: 'p' })).toMatch(/New session/);
    expect(hoxcProblem({ do: 'open', machine: 'nas' })).toMatch(/machine/i);
    expect(hoxcProblem({ do: 'send', text: 'x'.repeat(HOXC_MAX_TEXT + 1) })).toMatch(/longer/);
    expect(hoxcProblem({ do: 'new', project: 'p', agent: 'gpt' as never })).toMatch(/agent/);
  });
});

describe('summaries', () => {
  it('describes actions', () => {
    expect(describeHoxc({ do: 'allow', session: 'attention' })).toBe('hox-commander: allow prompt (first that needs you)');
    expect(describeHoxc({ do: 'open' })).toBe('hox-commander: open session');
    expect(describeHoxc({ do: 'send', text: 'continue' })).toBe('hox-commander: send “continue”');
    expect(describeHoxc({ do: 'new', project: 'my-project', machine: 'nas', agent: 'codex' })).toBe('hox-commander: new session in my-project on nas with codex');
    expect(describeHoxc({ do: 'wake', machine: 'nas' })).toBe('hox-commander: wake nas');
    expect(describeHoxc({ do: 'next' })).toBe('hox-commander: next page of sessions');
  });

  it('names actions under knobs and rollers', () => {
    expect(shortHoxc({ do: 'prev' })).toBe('Sessions');
    expect(shortHoxc({ do: 'wake', machine: 'nas' })).toBe('nas');
    expect(shortHoxc({ do: 'allow' })).toBe('Allow');
  });

  it('suggests names, matching ones first', () => {
    const names = [{ id: 'p1', name: 'website' }, { id: 'p2', name: 'my-project' }, { id: 'p3', name: 'project-x' }];
    expect(searchNames(names, '')).toEqual(['website', 'my-project', 'project-x']);
    expect(searchNames(names, 'proj')).toEqual(['project-x', 'my-project']);
    expect(searchNames(names, 'p1')).toEqual(['website']);
  });
});

describe('widgets', () => {
  it('leaves out defaults and blank filters', () => {
    expect(updateHoxcSession({ kind: 'hoxc_session', slot: 2, machine: 'nas' }, { slot: 0, view: 'active', machine: ' ' })).toEqual({ kind: 'hoxc_session' });
    expect(updateHoxcSession({ kind: 'hoxc_session' }, { view: 'attention', project: ' my-project ', agent: 'codex', slot: 300 })).toEqual({ kind: 'hoxc_session', view: 'attention', project: 'my-project', agent: 'codex', slot: 255 });
    expect(updateHoxcUsage({ kind: 'hoxc_usage', bucket: 'seven_day' }, { bucket: 'five_hour', account: '' })).toEqual({ kind: 'hoxc_usage' });
    expect(updateHoxcUsage({ kind: 'hoxc_usage' }, { bucket: 'seven_day', account: 'Work' })).toEqual({ kind: 'hoxc_usage', bucket: 'seven_day', account: 'Work' });
  });
});

describe('the hox-commander template', () => {
  it('holds only actions the service accepts', () => {
    const keys = template.profile.page[0].key as KeyConfig[];
    const actions = keys.flatMap((k) => (k.press && 'hoxc' in k.press ? [k.press.hoxc] : []));
    expect(actions.length).toBeGreaterThan(5);
    for (const a of actions) expect(hoxcProblem(a), JSON.stringify(a)).toBeUndefined();
  });
});
