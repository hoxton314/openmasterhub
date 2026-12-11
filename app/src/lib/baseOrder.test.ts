import { describe, expect, it } from 'vitest';
import { orderBases } from './baseOrder';
import type { ModuleState } from './types';

const mod = (serial: string, kind: ModuleState['kind'], base: string) => ({ serial, kind, base }) as ModuleState;

describe('several Bases', () => {
  const modules = [mod('B1', 'base', 'B1'), mod('K1', 'keypad', 'B1'), mod('B2', 'base', 'B2'), mod('F2', 'fader', 'B2')];

  it('keeps the service order unless the user set one', () => {
    expect(orderBases(modules)).toEqual(['B1', 'B2']);
    expect(orderBases(modules, ['B2'])).toEqual(['B2', 'B1']);
    // A Base no longer connected is skipped.
    expect(orderBases(modules, ['B3', 'B2', 'B1'])).toEqual(['B2', 'B1']);
  });
});
