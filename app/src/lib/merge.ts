// Merged keys: one key over several (`span` = [columns, rows] from its `index` at the top left).
// The keys under it stay in the config, hidden. Mirrors `KeyConfig::covers` and `shown_at` in
// masterhub-core's config.rs.

import type { KeyConfig } from './types';

export const KEY_COLS = 5;
export const KEY_ROWS = 3;

export type Span = [number, number];
type Spanned = Pick<KeyConfig, 'index' | 'span'>;

export const spanOf = (k: Spanned | undefined): Span => k?.span ?? [1, 1];

export function isMerged(k: Spanned | undefined): boolean {
  const [w, h] = spanOf(k);
  return w !== 1 || h !== 1;
}

/** Column and row of key `index` counted from the merged key's first; undefined outside it. */
export function cellOf(k: Spanned, index: number): [number, number] | undefined {
  const [w, h] = spanOf(k);
  const x = (index % KEY_COLS) - (k.index % KEY_COLS);
  const y = Math.floor(index / KEY_COLS) - Math.floor(k.index / KEY_COLS);
  return x >= 0 && y >= 0 && x < w && y < h ? [x, y] : undefined;
}

export const covers = (k: Spanned, index: number) => !!cellOf(k, index);

/** The key shown at `index`: the merged key over it, else its own. */
export function keyAt<T extends Spanned>(keys: T[] | undefined, index: number): T | undefined {
  return keys?.find((k) => isMerged(k) && covers(k, index)) ?? keys?.find((k) => k.index === index);
}

/** The keys of `keys` that `k` hides. */
export const hiddenBy = <T extends Spanned>(keys: T[] | undefined, k: Spanned): T[] =>
  (keys ?? []).filter((x) => x.index !== k.index && covers(k, x.index));

/** Whether key `index` can take `span`: on the keypad and off the other merged keys. */
export function fits(keys: Spanned[] | undefined, index: number, span: Span): boolean {
  const [w, h] = span;
  if (w < 1 || h < 1 || w > KEY_COLS - (index % KEY_COLS) || h > KEY_ROWS - Math.floor(index / KEY_COLS)) return false;
  const k = { index, span };
  if (!isMerged(k)) return true;
  const others = (keys ?? []).filter((x) => x.index !== index && isMerged(x));
  return !Array.from({ length: KEY_COLS * KEY_ROWS }, (_, i) => i).some((i) => covers(k, i) && others.some((o) => covers(o, i)));
}

/** Whether `span` fits at `index` without hiding a key that is set there. */
export const isFree = (keys: Spanned[] | undefined, index: number, span: Span) => fits(keys, index, span) && !hiddenBy(keys, { index, span }).length;
