// The service turns screen images to read upright on the desk; the inspector turns the live
// picture back to show it as the screen sees it.

import { hub } from '../../lib/hub.svelte';
import type { ModuleKind } from '../../lib/types';

/** `serial`: the module asked about when several of a kind are connected. */
export function faceTurn(kind: ModuleKind, serial?: string): number {
  return hub.config.upright === false ? 0 : (((hub.modules.find((m) => m.serial === serial) ?? hub.modules.find((m) => m.kind === kind))?.placement?.rotation ?? 0) + (hub.state.rotation ?? 0)) % 360;
}
