<!-- LED brightness of a whole module, or of one LED with `index`. Global, like the inspector's
     other brightness controls; 0 turns the LEDs off. -->
<script lang="ts">
  import { edit, hasCapability, hub } from '../../lib/hub.svelte';
  import { brightnessOf, withBrightness } from '../../lib/leds';
  import type { LedModule } from '../../lib/types';
  import Field from '../ui/Field.svelte';
  import ToggleRow from './ToggleRow.svelte';

  let { kind, index, label = 'LED brightness' }: { kind: LedModule; index?: number; label?: string } = $props();

  const perModule = $derived(hasCapability('module_brightness'));
  const id = $derived(`led-b-${kind}-${index ?? 'all'}`);
  const b = $derived(hub.config.leds?.brightness);
  // An older service only has one level for everything.
  const level = $derived(perModule ? brightnessOf(b, kind, index) : brightnessOf(b, 'base'));
  const mixed = $derived(perModule && index === undefined && level === undefined && Array.isArray(typeof b === 'object' ? b[kind] : undefined));
  const shown = $derived(level ?? 100);
  const scope = $derived(index === undefined ? 'This module' : 'This light');
  const help = $derived(
    !perModule ? 'Same for every module. Update the service to set it per module.'
    : mixed ? 'The lights of this module differ; moving the slider sets them all.'
    : shown === 0 ? `Off. ${scope} only.`
    : `${shown}%. ${scope} only; 0 turns ${index === undefined ? 'its lights' : 'it'} off.`,
  );

  function set(v: number) {
    edit((c) => {
      const leds = (c.leds ??= {});
      leds.brightness = perModule ? withBrightness(leds.brightness, kind, v, index) : Math.max(1, v);
    }, { label: `change ${kind} LED brightness`, coalesce: `led-b:${kind}:${index ?? 'all'}` });
  }
</script>

<Field {label} {id} {help}>
  <input {id} class="range" type="range" min={perModule ? 0 : 1} max="100" value={shown} onchange={(e) => set(+e.currentTarget.value)} />
</Field>
{#if perModule}
  <ToggleRow label={index === undefined ? 'Lights off' : 'Light off'} checked={level === 0} onchange={(off) => set(off ? 0 : 100)} />
{/if}

<style>
  .range {
    width: 100%;
    accent-color: var(--color-accent-fill);
  }
</style>
