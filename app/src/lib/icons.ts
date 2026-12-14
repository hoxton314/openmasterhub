// The built-in icons of `icon = "<name>"` faces. The set is the one the service draws from
// (crates/masterhub-core/assets), so the picker never offers an icon it cannot show.

import set from '../../../crates/masterhub-core/assets/lucide.json';

const icons = set as Record<string, string>;
export const ICON_NAMES = Object.keys(icons);

/** Shown before anything is typed: what keys usually do. */
const COMMON = [
  'mic', 'mic-off', 'volume-2', 'volume-x', 'headphones', 'speaker', 'play', 'pause',
  'square', 'skip-back', 'skip-forward', 'music', 'video', 'video-off', 'camera', 'circle-dot',
  'radio', 'monitor', 'screen-share', 'message-square', 'phone', 'phone-off', 'timer', 'clock',
  'house', 'folder', 'arrow-left', 'arrow-right', 'terminal', 'code', 'globe', 'gamepad-2',
  'copy', 'clipboard-paste', 'undo-2', 'redo-2', 'save', 'search', 'lock', 'power',
].filter((n) => n in icons);

export const hasIcon = (name: string) => Object.hasOwn(icons, name);

/** Names holding every word of `query`, those starting with it first; the common ones when empty. */
export function searchIcons(query: string, limit = 120): string[] {
  const words = query.trim().toLowerCase().split(/[\s-]+/).filter(Boolean);
  if (!words.length) return COMMON;
  const first = words.join('-');
  const rank = (n: string) => (n === first ? 0 : n.startsWith(first) ? 1 : 2);
  return ICON_NAMES.filter((n) => words.every((w) => n.includes(w)))
    .sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
    .slice(0, limit);
}

/** The SVG of a bundled icon, in the text colour around it; empty for an unknown name. */
export const iconSvg = (name: string) =>
  hasIcon(name)
    ? `<svg viewBox="0 0 24 24" width="100%" height="100%" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${icons[name]}</svg>`
    : '';
