// What is wrong with the hardware, if anything (S06). `HardwareState` shows it; the editor area can
// mount `HardwareState` in place of its canvas while `hardwareIssue()` is not undefined.

import { invoke } from '../../lib/backend';
import { hub } from '../../lib/hub.svelte';
import type { ModuleState } from '../../lib/types';

export type HardwareIssue = 'no-modules' | 'replug' | 'vendor-app' | 'firmware';

/** Modules on firmware the service needs updated, whose prompt was not dismissed this session. */
const dismissed = $state<string[]>([]);
const firmwareKey = (m: ModuleState) => `${m.serial}@${m.firmware ?? ''}`;

export function outdated(): ModuleState[] {
  return hub.modules.filter((m) => m.firmware_update && !dismissed.includes(firmwareKey(m)));
}

/** "Continue anyway": hide the firmware prompt until the app restarts or the firmware changes. */
export function dismissFirmware() {
  for (const m of outdated()) dismissed.push(firmwareKey(m));
}

export interface VendorApp {
  name: string;
  pid: number;
}

/** The vendor MasterHUB app, when it runs next to masterhubd (`null` when not, or unknown). */
export async function vendorApp(): Promise<VendorApp | null> {
  return (await invoke<VendorApp | null>('vendor_app').catch(() => null)) ?? null;
}

/** The first problem to show, vendor app first (it causes the replug). */
export function hardwareIssue(vendor: VendorApp | null = null): HardwareIssue | undefined {
  if (!hub.online) return undefined;
  if (vendor) return 'vendor-app';
  if (!hub.modules.length) return 'no-modules';
  if (hub.modules.some((m) => m.needs_replug)) return 'replug';
  if (outdated().length) return 'firmware';
  return undefined;
}
