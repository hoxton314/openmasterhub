import { describe, expect, it } from 'vitest';
import { cellOf, fits, hiddenBy, isFree, keyAt } from './merge';

const keys = [{ index: 1, span: [2, 3] as [number, number] }, { index: 3 }, { index: 6 }];

describe('merged keys (same layout as the Rust test)', () => {
  it('shows the merged key on every key it covers', () => {
    for (const i of [1, 2, 6, 7, 11, 12]) expect(keyAt(keys, i)?.index, `key ${i}`).toBe(1);
    expect(keyAt(keys, 3)?.index).toBe(3);
    for (const i of [0, 5, 8, 10, 13]) expect(keyAt(keys, i), `key ${i}`).toBeUndefined();
    expect(cellOf(keys[0], 12)).toEqual([1, 2]);
    expect(hiddenBy(keys, keys[0]).map((k) => k.index)).toEqual([6]);
  });
  it('fits on the keypad and off other merged keys', () => {
    expect(fits(undefined, 4, [2, 1])).toBe(false);
    expect(fits(undefined, 10, [1, 2])).toBe(false);
    expect(fits(undefined, 0, [5, 3])).toBe(true);
    expect(fits(keys, 0, [2, 1])).toBe(false);
    expect(fits(keys, 1, [3, 3])).toBe(true);
    expect(fits(keys, 3, [2, 3])).toBe(true);
    expect(isFree(keys, 1, [2, 3])).toBe(false);
    expect(isFree(keys, 8, [2, 2])).toBe(true);
  });
});
