// Display combos for Settings › Keyboard shortcuts, rendered as caps by KeyCombo.
import { appShortcut } from '../../lib/appShortcuts';

export interface Shortcut {
  combo: string;
  label: string;
}

export const SHORTCUT_GROUPS: { title: string; items: Shortcut[] }[] = [
  {
    title: 'Everywhere',
    items: [
      { combo: appShortcut('search', 'combo'), label: 'Search profiles, controls, actions and settings' },
      { combo: appShortcut('undo', 'combo'), label: 'Undo the last change' },
      { combo: appShortcut('redo', 'combo'), label: 'Redo' },
      { combo: 'esc', label: 'Close a dialog or the search, or clear the selection' },
    ],
  },
  {
    title: 'Search',
    items: [
      { combo: 'up', label: 'Move up the results' },
      { combo: 'down', label: 'Move down the results' },
      { combo: 'enter', label: 'Open the highlighted result' },
    ],
  },
  {
    title: 'Editor',
    items: [
      { combo: 'left', label: 'Move to the control on the left (arrow keys)' },
      // The mock only exists in dev builds (browser preview).
      ...(import.meta.env.DEV ? [{ combo: 'i', label: 'In the browser preview: simulate a key press' }] : []),
    ],
  },
];
