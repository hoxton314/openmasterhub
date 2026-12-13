import { beforeEach, describe, expect, it, vi } from 'vitest';
import { followUserThemes, loadUserThemes, type UserThemeFile, setUserThemes, theme } from './theme.svelte';
import * as backend from '../backend';

const file = (id: string, extra: object, tokens: object = {}) => ({ file: `${id}.json`, json: JSON.stringify({ schemaVersion: 1, id, name: id, appearance: 'dark', inherits: 'dark', tokens, ...extra }) });
const listed = () => theme.list.filter((t) => t.source === 'user').map((t) => t.id).sort();

beforeEach(() => setUserThemes([]));

describe('setUserThemes', () => {
  it('keeps valid themes and reports broken ones', () => {
    setUserThemes([file('good', {}, { color: { accent: '#FF00AA' } }), file('bad', {}, { color: { bg: '{color.nope}' } })]);
    expect(listed()).toEqual(['good']);
    expect(theme.problems.map((p) => p.file)).toEqual(['bad.json']);
  });

  it('drops children of a broken parent, whatever the file order', () => {
    // `child` overrides the token whose reference is dangling in `parent`, so it resolves while
    // `parent` is still listed and only breaks once `parent` has been dropped.
    const broken = { color: { bg: '{color.nope}' } };
    const parent = file('parent', {}, broken);
    const child = file('child', { inherits: 'parent' }, { color: { bg: '#101010' } });
    const grandchild = file('grandchild', { inherits: 'child' });
    for (const order of [[parent, child, grandchild], [grandchild, child, parent], [child, grandchild, parent]]) {
      setUserThemes(order);
      expect(listed()).toEqual([]);
      expect(theme.problems.map((p) => p.file).sort()).toEqual(['child.json', 'grandchild.json', 'parent.json']);
    }
  });
});

describe('live theme updates', () => {
  it('falls back to Dark on an initial failure and recovers on the next read', async () => {
    vi.resetModules();
    const fresh = await import('./theme.svelte');
    const api = await import('../backend');
    const read = vi.spyOn(api, 'invoke').mockRejectedValueOnce(new Error('offline'));
    try {
      fresh.setThemeSettings({ theme: 'orchid' });
      await fresh.loadUserThemes();
      expect(fresh.theme.active).toBe('dark');
      expect(fresh.theme.problems.map((p) => p.file)).toContain('orchid.json');
      read.mockResolvedValueOnce([file('orchid', {})]);
      await fresh.loadUserThemes();
      expect(fresh.theme.active).toBe('orchid');
      expect(fresh.theme.problems).toEqual([]);
    } finally {
      read.mockRestore();
    }
  });

  it('follows edits and deletion, ignores stale reads and keeps themes on IPC failure', async () => {
    let changed!: () => void;
    const listen = vi.spyOn(backend, 'listen').mockImplementation(async (_, handler) => {
      changed = () => handler({ payload: undefined });
    });
    const read = vi.spyOn(backend, 'invoke').mockResolvedValueOnce([file('initial', {})]);
    try {
      await followUserThemes();
      expect(listen).toHaveBeenCalledWith('hub:themes-changed', expect.any(Function));
      expect(listed()).toEqual(['initial']);
      let finish!: (files: UserThemeFile[]) => void;
      read.mockReturnValueOnce(new Promise<UserThemeFile[]>((resolve) => { finish = resolve; }));
      const slow = loadUserThemes();
      read.mockResolvedValueOnce([file('updated', {})]);
      changed();
      await vi.waitFor(() => expect(listed()).toEqual(['updated']));
      finish([file('stale', {})]);
      await slow;
      expect(listed()).toEqual(['updated']);
      read.mockRejectedValueOnce(new Error('offline'));
      await loadUserThemes();
      expect(listed()).toEqual(['updated']);
      read.mockResolvedValueOnce([]);
      await loadUserThemes();
      expect(listed()).toEqual([]);
    } finally {
      vi.restoreAllMocks();
    }
  });
});
