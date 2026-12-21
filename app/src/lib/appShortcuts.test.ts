import { afterEach, expect, it, vi } from 'vitest';
import { prettyKeys } from './keys';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

it.each([
  ['MacIntel', '⌘', '⇧', '⌘K', '⌘Z', '⌘⇧Z'],
  ['Win32', 'Ctrl', 'Shift', 'Ctrl K', 'Ctrl+Z', 'Ctrl Shift Z'],
  ['Linux x86_64', 'Ctrl', 'Shift', 'Ctrl K', 'Ctrl+Z', 'Ctrl Shift Z'],
])('labels app shortcuts on %s without remapping configured keys', async (platform, modifier, shift, search, undo, redo) => {
  vi.stubGlobal('navigator', { platform });
  const { appModifier, appShortcut } = await import('./appShortcuts');
  const { SHORTCUT_GROUPS } = await import('../components/settings/shortcuts');
  expect(appModifier).toBe(modifier);
  expect(appShortcut('search')).toBe(search);
  expect(appShortcut('undo', 'inline')).toBe(undo);
  expect(appShortcut('redo')).toBe(redo);
  expect(SHORTCUT_GROUPS[0].items.map(({ combo }) => prettyKeys(combo))).toEqual([
    [modifier, 'K'], [modifier, 'Z'], [modifier, shift, 'Z'], ['Esc'],
  ]);
  expect(prettyKeys('ctrl+shift+z')).toEqual(['Ctrl', 'Shift', 'Z']);
});
