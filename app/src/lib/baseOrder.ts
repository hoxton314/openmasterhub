import type { ModuleState } from './types';

/**
 * Bases (by serial) in the order they are drawn: as in `order` (the user's), the rest after
 * them in the service's order (the main Base first).
 */
export function orderBases(modules: ModuleState[], order: string[] = []): string[] {
  const seen = [...new Set(modules.flatMap((m) => (m.base === undefined ? [] : [m.base])))];
  const rank = (b: string) => (order.includes(b) ? order.indexOf(b) : order.length + seen.indexOf(b));
  return seen.sort((a, b) => rank(a) - rank(b));
}
