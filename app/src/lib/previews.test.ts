import { expect, it, vi } from 'vitest';
import { faceOf } from './previews.svelte';
import type { Face } from './types';

vi.mock('./backend', () => ({ invoke: vi.fn() }));

it('includes a cover outline in the preview cache key only when configured', () => {
  const face: Face = { widget: { kind: 'now_playing' } };
  expect(faceOf(face)).toStrictEqual(face);
  const outlined = { ...face, outline_color: '#102030' };
  expect(faceOf(outlined)).toStrictEqual(outlined);
});
