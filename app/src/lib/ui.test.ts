import { describe, expect, it } from 'vitest';
import { hashOf, parseHash, type Route } from './ui.svelte';

describe('the place in the URL', () => {
  it('keeps the area, the sub-view and its names', () => {
    const route: Route = { view: 'setup-detail', setup: 'Gry & praca? #1 ąę' };
    expect(parseHash(hashOf('setups', route))).toEqual({ area: 'setups', route });
    expect(parseHash(hashOf('editor', null))).toEqual({ area: 'editor', route: null });
    expect(hashOf('global', { view: 'audio-groups' })).toBe('#global/audio-groups');
  });

  it('leaves out momentary flags and unknown areas', () => {
    expect(hashOf('setups', { view: 'setup-detail', setup: 'Work', tester: true })).toBe('#setups/setup-detail?setup=Work');
    expect(parseHash('#nowhere/x')).toBeUndefined();
    expect(parseHash('')).toBeUndefined();
  });
});
