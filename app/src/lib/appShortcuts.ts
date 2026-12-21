// Display only. Configured key actions and setup triggers use literal modifiers.
const mac = typeof navigator !== 'undefined' && navigator.platform?.startsWith('Mac');
export const appModifier = mac ? '⌘' : 'Ctrl';

export function appShortcut(action: 'search' | 'undo' | 'redo', format: 'hint' | 'inline' | 'combo' = 'hint'): string {
  const caps = [appModifier];
  if (action === 'redo') caps.push(mac ? '⇧' : 'Shift');
  caps.push(action === 'search' ? 'K' : 'Z');
  if (format === 'combo') return caps.join('+');
  return caps.join(mac ? '' : format === 'inline' ? '+' : ' ');
}
