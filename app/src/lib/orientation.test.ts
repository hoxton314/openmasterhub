import { describe, expect, it } from 'vitest';
import { facingOf, orientationOf, setOrientation, withFacing } from './orientation';
import type { Config } from './types';

const cfg = (c: Partial<Config> = {}): Config => ({ backlight: 80, ...c });

describe('orientation', () => {
  it('reads a Base its own, else the global one', () => {
    const c = cfg({ orientation: 'landscape', base: [{ serial: 'B', orientation: 'portrait' }] });
    expect(orientationOf(c, 'A')).toBe('landscape');
    expect(orientationOf(c, 'B')).toBe('portrait');
    expect(orientationOf(cfg(), 'A')).toBe('auto');
  });

  it('pins one Base and drops what equals the global one', () => {
    const c = cfg();
    setOrientation(c, 'portrait', 'B');
    expect(c.base).toEqual([{ serial: 'B', orientation: 'portrait' }]);
    setOrientation(c, 'auto', 'B');
    expect(c.base).toBeUndefined();
  });

  it('with one Base sets the global one and drops its own', () => {
    const c = cfg({ base: [{ serial: 'B', orientation: 'portrait' }] });
    setOrientation(c, 'landscape', undefined, 'B');
    expect(c.orientation).toBe('landscape');
    expect(c.base).toBeUndefined();
    setOrientation(c, 'auto');
    expect(c.orientation).toBeUndefined();
  });

  it('keeps the flip when switching', () => {
    expect(withFacing('landscape_flipped', 'portrait')).toBe('portrait_flipped');
    expect(withFacing('landscape_flipped', 'auto')).toBe('auto');
    expect(facingOf('portrait_flipped')).toBe('portrait');
  });
});
