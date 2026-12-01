import { describe, expect, it } from 'vitest';
import { compareVersions, newestFor, noteLines, readReleases } from './updates';

const api = [
  { tag_name: 'v2.1.0-beta.2', prerelease: true, html_url: 'https://github.com/hoxton314/openmasterhub/releases/tag/v2.1.0-beta.2', body: 'beta' },
  { tag_name: 'v2.0.1', prerelease: false, html_url: 'https://evil.example/x', body: '## Fixes\n- **One** [thing](https://x)\n![shot](https://x/y.png)\n\nText `code`' },
  { tag_name: 'v2.0.0', prerelease: false, html_url: 'https://github.com/hoxton314/openmasterhub/releases/tag/v2.0.0', body: null },
  { tag_name: 'v3.0.0', draft: true },
  { tag_name: 'nightly' },
];

describe('update notice', () => {
  it('orders versions like semver', () => {
    const sorted = ['2.1.0', '2.0.0', '2.1.0-beta.10', '2.1.0-beta.2', '2.1.0-alpha', 'v2.0.1', '0.8.0'].sort(compareVersions);
    expect(sorted).toEqual(['0.8.0', '2.0.0', 'v2.0.1', '2.1.0-alpha', '2.1.0-beta.2', '2.1.0-beta.10', '2.1.0']);
    expect(compareVersions('v2.0.0', '2.0.0')).toBe(0);
  });

  it('reads releases, without drafts and odd tags, and keeps links on the project', () => {
    const list = readReleases(api);
    expect(list.map((r) => r.version)).toEqual(['2.1.0-beta.2', '2.0.1', '2.0.0']);
    expect(list[0].experimental).toBe(true);
    expect(list[1].url).toBe('https://github.com/hoxton314/openmasterhub/releases/tag/v2.0.1');
    expect(() => readReleases({ message: 'rate limited' })).toThrow();
  });

  it('offers the newest newer release, experimental only when asked', () => {
    const list = readReleases(api);
    expect(newestFor(list, '2.0.0', false)?.version).toBe('2.0.1');
    expect(newestFor(list, '2.0.0', true)?.version).toBe('2.1.0-beta.2');
    expect(newestFor(list, '2.0.1', false)).toBeUndefined();
    expect(newestFor(list, '2.1.0-beta.2', true)).toBeUndefined();
    expect(newestFor(list, '2.0.0-beta.6', false)?.version).toBe('2.0.1');
  });

  it('turns release notes into plain lines', () => {
    expect(noteLines(api[1].body as string)).toEqual([
      { kind: 'heading', text: 'Fixes' },
      { kind: 'item', text: 'One thing' },
      { kind: 'text', text: 'Text code' },
    ]);
  });
});
