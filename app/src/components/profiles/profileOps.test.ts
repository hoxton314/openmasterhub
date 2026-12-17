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
