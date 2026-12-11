<!-- A module LED colour (base light, knob ring, fader track). Writes to the module's own lights
     when it has them, else to the profile's own LED override when it has one, else to the global
     colours. -->
<script lang="ts">
  import { currentProfile, edit, editor, hasCapability, hub, moduleLeds, moduleLedsMut } from '../../lib/hub.svelte';
  import { ownLights, shareLights } from '../../lib/moduleLeds';
  import Segmented from '../ui/Segmented.svelte';
  import { LED_COLORS } from '../../lib/palette';
  import type { Leds } from '../../lib/types';
  import ColorField from '../ui/ColorField.svelte';
  import Hint from './Hint.svelte';

  let { kind, index = 0, label = 'Colour', serial: module }: { kind: 'base' | 'fader' | 'knob'; index?: number; label?: string; serial?: string } = $props();

  const serial = $derived(module ?? editor.module);
  const profile = $derived(currentProfile());
  const mod = $derived(moduleLeds(serial));
  const own = $derived(!!profile?.leds);
  const twins = $derived(hub.modules.filter((m) => m.kind === kind).length);
  const every = $derived(kind === 'base' ? 'every Base' : `every ${kind} module`);
  // With two modules of a kind, which of them a change goes to.
  const scoped = $derived(hasCapability('module_leds') && !!serial && !!profile && (twins > 1 || !!mod));
  const scope = $derived(mod ? 'module' : 'all');
  const SCOPES = $derived([
    { value: 'module', label: kind === 'base' ? 'This Base' : 'This module' },
    { value: 'all', label: `Every ${kind === 'base' ? 'Base' : `${kind} module`}` },
  ]);
  function setScope(v: string) {
    if (!serial) return;
    if (v === 'module') ownLights(serial, kind);
    else shareLights(serial, kind);
  }
  const pick = (v: string | string[] | undefined) => (Array.isArray(v) ? v[index] : v);
  const value = $derived(pick(mod?.leds[kind]) ?? pick(profile?.leds?.[kind]) ?? pick(hub.config.leds?.[kind]));
  const hint = $derived(
    mod ? `This ${kind === 'base' ? 'Base' : `${kind} module`} only${mod.profile === profile?.name ? `, in ${mod.profile}` : `, set in ${mod.profile}`}. Its brightness and changes are its own too.`
    : own ? `Set for ${profile?.name} only${twins > 1 ? `, on ${every}` : ''}.`
    : `Global colour, the same in every profile${twins > 1 ? ` and on ${every}` : ''}. Override it from the profile overview.`,
  );

  function set(color: string | undefined) {
    const name = profile?.name;
    const s = mod ? serial : undefined;
    edit((c) => {
      const target: Leds | undefined = s ? moduleLedsMut(c, s) : own ? c.profile?.find((p) => p.name === name)?.leds : (c.leds ??= {});
      if (!target) return;
      if (kind === 'base') {
        target.base = color;
        return;
      }
      const n = kind === 'fader' ? 5 : 3;
      const cur = target[kind];
      const list = Array.from({ length: n }, (_, k) => (Array.isArray(cur) ? cur[k] : cur) ?? '#ffffff');
      list[index] = color ?? '#ffffff';
      target[kind] = list;
    }, { label: `change ${kind} light`, coalesce: `led:${serial ?? ''}:${kind}:${index}` });
  }
</script>

{#if scoped}<Segmented label="Applies to" full options={SCOPES} value={scope} onchange={setScope} />{/if}
<ColorField {label} {value} swatches={LED_COLORS} resettable={false} onchange={set} />
<Hint>{hint}</Hint>
