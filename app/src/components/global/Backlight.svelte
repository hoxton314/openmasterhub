<!-- Backlight and orientation of the displays. -->
<script lang="ts">
  import { orderBases } from '../../lib/baseOrder';
  import { edit, hasCapability, hub } from '../../lib/hub.svelte';
  import { ui } from '../../lib/ui.svelte';
  import { backlightOf } from '../../lib/leds';
  import type { Orientation } from '../../lib/types';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import Select from '../ui/Select.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Toggle from '../ui/Toggle.svelte';
  import Row from '../settings/Row.svelte';

  const keypad = $derived(backlightOf(hub.config.backlight, 'keypad'));
  const dial = $derived(backlightOf(hub.config.backlight, 'dial'));
  const idle = $derived(hub.config.idle_minutes ?? 0);
  // Keep custom intervals from config.toml selectable.
  const intervals = $derived([...new Set([0, 5, 15, 30, 60, 120, idle])].sort((a, b) => a - b));
  const orientation = $derived(hub.config.orientation ?? 'auto');
  const base = $derived(orientation.replace('_flipped', '') as 'auto' | 'portrait' | 'landscape');
  const flipped = $derived(orientation.endsWith('_flipped'));
  const several = $derived(orderBases(hub.modules, ui.baseOrder).length > 1 && hasCapability('base_orientation'));

  function setOrientation(base: 'auto' | 'portrait' | 'landscape', flip: boolean) {
    const value: Orientation = base === 'auto' ? 'auto' : flip ? (`${base}_flipped` as Orientation) : base;
    edit((c) => (c.orientation = value === 'auto' ? undefined : value), { label: 'orientation' });
  }
</script>

<section>
  <SectionLabel as="h2">Backlight and orientation</SectionLabel>
  <Row label="Backlight" help={keypad === dial ? 'Brightness of the key and dial screens' : `Keypad ${keypad}, dial ${dial}; moving the slider sets both. Set them separately on each module.`}>
    <input
      type="range"
      min="0"
      max="100"
      aria-label="Backlight"
      value={keypad}
      oninput={(e) => edit((c) => (c.backlight = Number((e.currentTarget as HTMLInputElement).value)), { label: 'backlight', coalesce: 'backlight' })} />
    <output class="t-mono">{keypad}</output>
  </Row>
  {#if hasCapability('idle_minutes')}
    <Row label="Sleep after" help="Turn off displays and LEDs after this long without hub input. The first gesture wakes the hub without running an action.">
      <Select id="idle-minutes" value={idle}
        options={intervals.map((value) => ({ value, label: value ? `${value} min` : 'Never' }))}
        onchange={(v) => edit((c) => (c.idle_minutes = v || undefined), { label: 'sleep after' })} />
    </Row>
  {/if}
  {#if hasCapability('hyprland_dpms')}
    <Row label="Sleep with monitors" help="Turn off the hub displays and LEDs when all Hyprland monitors sleep. The first hub input wakes them without running an action.">
      <Toggle title="Sleep with monitors" checked={hub.config.hyprland_dpms ?? false}
        onchange={(v) => edit((c) => (c.hyprland_dpms = v || undefined), { label: 'sleep with monitors' })} />
    </Row>
  {/if}
  <Row label="Orientation" help={several ? "Every Base without its own (set one on the canvas or in its inspector). Auto follows each Base's tilt sensor" : "Auto follows the hub's tilt sensor where it has one"}>
    <Segmented
      label="Orientation"
      value={base}
      onchange={(v) => setOrientation(v, flipped)}
      options={[
        { value: 'auto', label: 'Auto' },
        { value: 'portrait', label: 'Portrait' },
        { value: 'landscape', label: 'Landscape' },
      ]} />
  </Row>
  <Row label="Flipped" help="Turn the layout 180°">
    <Toggle title="Flipped" checked={flipped} onchange={(v) => setOrientation(base, v)} />
  </Row>
</section>

<style>
  section {
    display: grid;
  }
  input[type='range'] {
    width: 160px;
    accent-color: var(--color-accent-fill);
  }
  output {
    width: 3ch;
    text-align: right;
    color: var(--color-text-2);
  }
</style>
