import { expect, it } from 'vitest';
import { hasIcon, iconSvg, searchIcons } from './icons';

it('finds icons by the words of their names', () => {
  expect(searchIcons('')).toContain('mic');
  expect(searchIcons('mic off')[0]).toBe('mic-off');
  expect(searchIcons('volume')[0]).toMatch(/^volume/);
  expect(searchIcons('no such thing')).toEqual([]);
  expect(hasIcon('constructor')).toBe(false);
  expect(iconSvg('mic')).toContain('<path');
  expect(iconSvg('nope')).toBe('');
});
