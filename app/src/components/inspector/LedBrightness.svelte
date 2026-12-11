<!-- LED brightness of a whole module, or of one LED with `index`. Global, unless the profile (or
     one of its bases) overrides this module's brightness: then it edits that override, so the
     slider always changes what the hub shows. A module with lights of its own edits those.
     0 turns the LEDs off. -->
<script lang="ts">
  import { currentProfile, edit, editor, hasCapability, hub, moduleLeds, moduleLedsMut } from '../../lib/hub.svelte';
  import { brightnessOf, brightnessOwner, withBrightness } from '../../lib/leds';
  import type { LedModule, Leds } from '../../lib/types';
  import Field from '../ui/Field.svelte';
  import Slider from '../ui/Slider.svelte';
  import ToggleRow from './ToggleRow.svelte';

  let { kind, index, label = 'LED brightness', serial: module }: { kind: LedModule; index?: number; label?: string; serial?: string } = $props();

  const perModule = $derived(hasCapability('module_brightness'));
  const id = $derived(`led-b-${kind}-${index ?? 'all'}`);
  // An older service only has one global level for everything.
  const owner = $derived(perModule ? brightnessOwner(hub.config, currentProfile()?.name, kind) : undefined);
  const serial = $derived(module ?? editor.module);
  // Its own lights win where they set this module's brightness.
  const mod = $derived(perModule ? moduleLeds(serial) : undefined);
  const modSets = $derived(!!mod && brightnessOf(mod.leds.brightness, kind, index) !== undefined);
  const b = $derived(owner === undefined ? hub.config.leds?.brightness : hub.config.profile?.find((p) => p.name === owner)?.leds?.brightness);
  const level = $derived(modSets ? brightnessOf(mod!.leds.brightness, kind, index) : perModule ? brightnessOf(b, kind, index) : brightnessOf(b, 'base'));
  const mixed = $derived(perModule && index === undefined && level === undefined && Array.isArray(typeof b === 'object' ? b[kind] : undefined));
  const shown = $derived(level ?? 100);
  const scope = $derived(index === undefined ? 'This module' : 'This light');
  const twins = $derived(hub.modules.filter((m) => m.kind === kind).length);
  const every = $derived(twins > 1 && kind !== 'base' ? ` on every ${kind} module` : '');
  const where = $derived(mod ? `${scope} of this ${kind} module only` : owner === undefined ? `${scope}${every}` : `${scope}${every}, set for ${owner} only`);
  const help = $derived(
    !perModule ? 'Same for every module. Update the service to set it per module.'
    : mixed ? 'The lights of this module differ; moving the slider sets them all.'
    : shown === 0 ? `Off. ${where}.`
    : `${shown}%. ${where}; 0 turns ${index === undefined ? 'its lights' : 'it'} off.`,
  );

  function set(v: number) {
    const name = owner;
    const s = mod ? serial : undefined;
    edit((c) => {
      const leds: Leds | undefined = s ? moduleLedsMut(c, s) : name === undefined ? (c.leds ??= {}) : c.profile?.find((p) => p.name === name)?.leds;
      if (!leds) return;
      leds.brightness = perModule ? withBrightness(leds.brightness, kind, v, index) : Math.max(1, v);
    }, { label: `change ${kind} LED brightness`, coalesce: `led-b:${serial ?? ''}:${kind}:${index ?? 'all'}` });
  }
</script>

<Field {label} {id} {help}>
  <Slider {id} min={perModule ? 0 : 1} value={shown} onchange={set} />
</Field>
{#if perModule}
  <ToggleRow label={index === undefined ? 'Lights off' : 'Light off'} checked={level === 0} onchange={(off) => set(off ? 0 : 100)} />
{/if}

