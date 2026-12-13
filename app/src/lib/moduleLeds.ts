// Lights of one module's own (`leds` in [[profile.module]]): turning them on and off.
import { zonesOf } from './conditions';
import { currentProfile, edit, hub, ledColor, moduleLeds } from './hub.svelte';
import { brightnessOf, brightnessOwner, LED_COUNT } from './leds';
import type { LedModule, LedZone, Leds, ModuleConfig } from './types';

const clone = <T>(x: T): T => JSON.parse(JSON.stringify(x));

/** What a `kind` module shows now, as a start for its own: colours, brightness and LED changes. */
function seedLeds(kind: LedModule): Leds {
  const profile = currentProfile();
  const n = LED_COUNT[kind];
  const leds: Leds = {};
  const colors = Array.from({ length: n }, (_, i) => ledColor(kind, i));
  if (kind === 'base') leds.base = colors[0];
  else if (colors.some((c) => c)) leds[kind] = colors.map((c) => c ?? '#ffffff');
  const owner = brightnessOwner(hub.config, profile?.name, kind);
  const b = owner === undefined ? hub.config.leds?.brightness : hub.config.profile?.find((p) => p.name === owner)?.leds?.brightness;
  const levels = Array.from({ length: n }, (_, i) => brightnessOf(b, kind, i));
  if (levels.some((l) => l !== undefined)) leds.brightness = { [kind]: n === 1 ? levels[0] : levels.map((l) => l ?? 100) };
  // Its own list replaces the profile's, so it takes the changes of its kind along.
  const mine = (z: LedZone) => (kind === 'base' ? z === 'base' : typeof z === 'object' && kind in z);
  leds.rule = clone(profile?.leds?.rule ?? hub.config.leds?.rule ?? [])
    .filter((r) => zonesOf(r).some(mine))
    .map((r) => {
      const zs = zonesOf(r).filter(mine);
      return { ...r, led: zs.length === 1 ? zs[0] : zs };
    });
  if (kind === 'knob') {
    leds.knob_mute_red = profile?.leds?.knob_mute_red ?? hub.config.leds?.knob_mute_red;
    leds.knob_mute_color = profile?.leds?.knob_mute_color ?? hub.config.leds?.knob_mute_color;
  }
  return leds;
}

/** Give module `serial` its own lights in the edited profile, starting from what it shows. */
export function ownLights(serial: string, kind: LedModule) {
  const name = currentProfile()?.name;
  const from = moduleLeds(serial);
  const leds = from ? clone(from.leds) : seedLeds(kind);
  edit((c) => {
    const p = c.profile?.find((x) => x.name === name);
    if (!p) return;
    p.module ??= [];
    let m: ModuleConfig | undefined = p.module.find((x) => x.serial === serial);
    if (!m) p.module.push((m = { serial }));
    m.leds = leds;
  }, { label: `own lights for a ${kind}` });
}

/** Back to the profile's lights for module `serial`. */
export function shareLights(serial: string, kind: LedModule) {
  const name = currentProfile()?.name;
  edit((c) => {
    const m = c.profile?.find((x) => x.name === name)?.module?.find((x) => x.serial === serial);
    if (m) delete m.leds;
  }, { label: `shared lights for a ${kind}` });
}
