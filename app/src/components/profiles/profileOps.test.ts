import { describe, expect, it } from 'vitest';
import type { Config, Profile } from '../../lib/types';
import { importProfiles } from './profileOps';

const profile = (name: string, base?: string): Profile => ({ name, ...(base ? { base } : {}) }) as Profile;

describe('importProfiles', () => {
  it('adds the profiles to the setup, renaming taken names and following bases', () => {
    const c = { profile: [profile('Desktop')], setup: [{ name: 'Work', profiles: ['Desktop'] }] } as unknown as Config;
    const names = importProfiles(c, [profile('Desktop'), profile('Blender', 'Desktop'), profile('Godot', 'Missing')], 'Work');
    expect(names).toEqual(['Desktop 2', 'Blender', 'Godot']);
    expect(c.profile!.map((p) => [p.name, p.base])).toEqual([
      ['Desktop', undefined],
      ['Desktop 2', undefined],
      ['Blender', 'Desktop 2'],
      ['Godot', undefined],
    ]);
    expect(c.setup![0].profiles).toEqual(['Desktop', 'Desktop 2', 'Blender', 'Godot']);
  });
  it('does not change the profiles it was given', () => {
    const given = [profile('A')];
    importProfiles({ profile: [profile('A')] } as Config, given, undefined);
    expect(given[0].name).toBe('A');
  });
});

describe('importProfiles references', () => {
  const key = (press: unknown) => ({ page: [{ name: 'Main', key: [{ index: 0, press }] }] });
  const at = (c: Config, name: string) => c.profile!.find((p) => p.name === name)!.page![0].key![0].press;

  it('retargets profile actions to renamed copies', () => {
    const c = { profile: [profile('Desktop')] } as unknown as Config;
    importProfiles(c, [profile('Desktop'), { name: 'Blender', ...key({ profile: 'Desktop' }) } as Profile], undefined);
    expect(at(c, 'Blender')).toEqual({ profile: 'Desktop 2' });
  });
  it('drops actions whose profile or setup the config lacks, and keeps steps', () => {
    const c = { profile: [profile('Desktop')], setup: [{ name: 'Work', profiles: ['Desktop'] }] } as unknown as Config;
    const dial = { cw: { setup: 'Gaming' }, ccw: { setup: 'next' }, press: { profile: 'pick' }, release: { setup: 'Work' } };
    importProfiles(c, [{ name: 'A', ...key({ profile: 'Missing' }), dial } as unknown as Profile], undefined);
    const a = c.profile!.find((p) => p.name === 'A')!;
    expect(a.page![0].key![0].press).toBeUndefined();
    expect(a.dial).toEqual({ ccw: { setup: 'next' }, press: { profile: 'pick' }, release: { setup: 'Work' } });
  });
});
