import { describe, expect, it } from 'vitest';
import type { Config, KeyConfig } from '../types';
import { commandList, commandsOf, creditAction, instantiate, isCommunity, listTemplates, moduleWarning, setSynced, uniqueName, type Template } from './index';
import { atLeast, readIndex, validateLibrary, validateTemplate } from './validate';

const config: Config = { backlight: 80, profile: [{ name: 'Blender' }, { name: 'Desktop' }] };

describe('templates', () => {
  it('lists the bundled templates', () => {
    expect(listTemplates('profile').map((t) => t.id)).toEqual(['blender', 'streaming', 'godot', 'volume-mixer', 'desktop-media', 'claude-sessions', 'desktop-fallback']);
    expect(listTemplates('setup').map((t) => t.name).sort()).toEqual(['Blank', 'Creative', 'Games', 'Streaming']);
    expect(listTemplates('control')).toHaveLength(4);
  });

  it('carries no images (game artwork stays in the user install)', () => {
    for (const t of [...listTemplates('profile'), ...listTemplates('setup'), ...listTemplates('control')]) expect(JSON.stringify(t)).not.toMatch(/"image"/);
  });

  it('instantiates a profile with a unique name, rule and base', () => {
    const t = listTemplates('profile')[0];
    const { profiles } = instantiate(t, config, { apps: ['blender*'], base: 'Desktop' });
    expect(profiles[0]).toMatchObject({ name: 'Blender 2', apps: ['blender*'], base: 'Desktop' });
    expect(t.profile?.name).toBe('Blender'); // the template itself is untouched
  });

  it('instantiates a setup template with its profiles', () => {
    const t = listTemplates('setup').find((x) => x.id === 'setup-creative')!;
    const r = instantiate(t, config);
    expect(r.setup).toMatchObject({ name: 'Creative', mode: 'follow', profiles: ['Blender 2'], fallback: 'Desktop 2' });
    expect(r.profiles.map((p) => p.name)).toEqual(['Blender 2', 'Desktop 2']);
  });

  it('warns about missing modules from the module list', () => {
    const mixer = listTemplates('profile').find((t) => t.id === 'volume-mixer')!;
    expect(moduleWarning(mixer, [{ kind: 'keypad' }, { kind: 'dial' }])).toBe('Uses faders, you have none: it will be skipped');
    expect(moduleWarning(mixer, [{ kind: 'keypad' }, { kind: 'fader' }])).toBeUndefined();
  });

  it('makes names unique', () => {
    expect(uniqueName(['A', 'A 2'], 'A')).toBe('A 3');
  });

  // The gate for library pull requests: every file in `library/templates/` has to pass.
  it('accepts every template in library/templates', () => {
    const all = (['profile', 'setup', 'control'] as const).flatMap((k) => listTemplates(k));
    for (const t of all) expect(validateTemplate(t), t.id).toEqual([]);
    expect(validateLibrary(all)).toEqual([]);
    const files = import.meta.glob('../../../../library/templates/*.json', { eager: true, import: 'default' }) as Record<string, Template>;
    for (const [path, t] of Object.entries(files)) expect(path.split('/').pop()).toBe(`${t.id}.json`);
  });

  const community = (over: Partial<Template> = {}): Template => ({
    id: 'krita',
    kind: 'profile',
    name: 'Krita',
    about: 'Brushes and layers',
    category: 'Creative',
    needs: ['keypad'],
    author: { name: 'Jane Doe', github: 'jane-doe' },
    version: '1.0.0',
    profile: { name: 'Krita', page: [{ name: 'Main', key: [{ index: 0, label: 'Term', press: { cmd: 'kitty' } }] }] },
    ...over,
  });

  it('rejects what a submission must not contain', () => {
    expect(validateTemplate(community())).toEqual([]);
    expect(validateTemplate(community({ author: undefined }))).toContain('author.name: required');
    expect(validateTemplate(community({ id: 'Bad Id' }))[0]).toMatch(/^id/);
    expect(validateTemplate(community({ version: '1' }))[0]).toMatch(/^version/);
    expect(validateTemplate(community({ profile: { name: 'K', page: [{ name: 'P', key: [{ index: 15 }] }] } }))[0]).toMatch(/index must be 0 to 14/);
    const keys = (key: KeyConfig[]) => validateTemplate(community({ profile: { name: 'K', page: [{ name: 'P', key }] } }));
    expect(keys([{ index: 0, span: [2, 2] }, { index: 2, span: [2, 1] }])).toEqual([]);
    expect(keys([{ index: 4, span: [2, 1] }])[0]).toMatch(/span must be/);
    expect(keys([{ index: 0, span: [2, 2] }, { index: 5, span: [3, 1] }])[0]).toMatch(/span must be/);
    expect(validateTemplate(community({ profile: { name: 'K', dial: { image: '/tmp/a.png' } } }))[0]).toMatch(/images are not allowed/);
    expect(validateTemplate({ ...community(), script: 'x' })).toContain('script: unknown field');
    expect(validateLibrary([community(), community()])).toEqual(['krita: id used twice']);
  });

  it('lists the commands a template runs and tells community from official', () => {
    expect(commandsOf(community())).toEqual(['kitty']);
    expect(commandList(community())).toEqual([{ where: 'Key 1 · press', cmd: 'kitty' }]);
    expect(isCommunity(community().author)).toBe(true);
  });

  it('a credit opens the GitHub profile unless the author chose a link or a nickname', () => {
    expect(creditAction({ name: 'Jane', github: 'jane-doe' })).toEqual({ kind: 'open', url: 'https://github.com/jane-doe', hint: 'github.com/jane-doe' });
    expect(creditAction({ name: 'Jane', github: 'jane-doe', handle: { service: 'Discord', name: 'jane.doe' } })).toEqual({ kind: 'copy', text: 'jane.doe', hint: 'Discord name jane.doe' });
    expect(creditAction({ name: 'Jane', github: 'jane-doe', url: 'https://jane.example/' })?.hint).toBe('jane.example');
    expect(creditAction({ name: 'Jane' })).toBeUndefined();
    expect(validateTemplate(community({ author: { name: 'Jane', handle: { service: 'Discord', name: 'jane.doe' } } }))).toEqual([]);
    expect(validateTemplate(community({ author: { name: 'Jane', handle: { service: 'Discord' } as never } }))[0]).toMatch(/^author.handle/);
    expect(listTemplates('profile').some((t) => isCommunity(t.author))).toBe(false);
  });

  it('reads a synced index: drops invalid and too-new templates, synced wins over bundled', () => {
    const index = { schema: 1, templates: [community(), community({ id: 'new', min_app: '99.0.0' }), community({ id: 'broken', version: 'x' }), community({ id: 'godot', name: 'Godot 4', profile: { name: 'Godot 4' } })] };
    const read = readIndex(index, '2.0.0');
    expect(read.map((t) => t.id)).toEqual(['krita', 'godot']);
    expect(() => readIndex({ schema: 2, templates: [] }, '2.0.0')).toThrow();
    expect(atLeast('2.1.0-beta.1', '2.1.0')).toBe(true);
    expect(atLeast('2.0.9', '2.1.0')).toBe(false);
    try {
      setSynced(read);
      const ids = listTemplates('profile').map((t) => t.id);
      expect(ids).toContain('krita');
      expect(ids.filter((id) => id === 'godot')).toHaveLength(1);
      expect(listTemplates('profile').find((t) => t.id === 'godot')?.name).toBe('Godot 4');
      expect(ids).toContain('blender'); // bundled ones the index lacks stay
    } finally {
      setSynced([]);
    }
  });
});
