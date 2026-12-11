import type { Config, Orientation } from './types';

/** An orientation without its flip, as the canvas switch shows it. */
export type Facing = 'auto' | 'portrait' | 'landscape';

export const facingOf = (o: Orientation): Facing => o.replace('_flipped', '') as Facing;

/** `facing`, upside down when `current` is (Auto has no flip). */
export function withFacing(current: Orientation, facing: Facing): Orientation {
  return facing !== 'auto' && current.endsWith('_flipped') ? `${facing}_flipped` : facing;
}

/** Orientation of the Base `serial`: its own `[[base]]` one, else the global one. */
export function orientationOf(c: Config, serial?: string): Orientation {
  return c.base?.find((b) => b.serial === serial)?.orientation ?? c.orientation ?? 'auto';
}

/**
 * Set the orientation of the Base `serial`, or the global one with no serial (which also drops
 * `only`'s own, so a single Base shows what was set). A Base's own equal to the global one is
 * dropped, and so is an empty `[[base]]`.
 */
export function setOrientation(c: Config, value: Orientation, serial?: string, only?: string) {
  if (serial === undefined) {
    c.orientation = value === 'auto' ? undefined : value;
    if (only) setOwn(c, only, undefined);
  } else {
    setOwn(c, serial, value === (c.orientation ?? 'auto') ? undefined : value);
  }
}

function setOwn(c: Config, serial: string, value: Orientation | undefined) {
  const bases = c.base ?? [];
  let b = bases.find((x) => x.serial === serial);
  if (!b && value === undefined) return;
  if (!b) bases.push((b = { serial }));
  if (value === undefined) delete b.orientation;
  else b.orientation = value;
  c.base = bases.filter((x) => Object.keys(x).some((k) => k !== 'serial'));
  if (!c.base.length) delete c.base;
}
