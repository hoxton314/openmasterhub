<!-- How long a key or the dial is held before its long-press action runs. -->
<script lang="ts">
  import { edit, hub } from '../../lib/hub.svelte';
  import { LONG_PRESS_MS } from '../../lib/types';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import Row from '../settings/Row.svelte';

  const ms = $derived(hub.config.long_press_ms ?? LONG_PRESS_MS);
</script>

<section>
  <SectionLabel as="h2">Long-press</SectionLabel>
  <Row label="Hold time" help="How long a key or the dial is held before its long-press action runs. Default {LONG_PRESS_MS} ms.">
    <input
      type="range"
      min="200"
      max={Math.max(2000, ms)}
      step="50"
      aria-label="Hold time"
      value={ms}
      oninput={(e) => {
        const v = Number((e.currentTarget as HTMLInputElement).value);
        edit((c) => (c.long_press_ms = v === LONG_PRESS_MS ? undefined : v), { label: 'long-press time', coalesce: 'long_press_ms' });
      }} />
    <output class="t-mono">{ms} ms</output>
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
    width: 7ch;
    text-align: right;
    color: var(--color-text-2);
  }
</style>
