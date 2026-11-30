<!-- A range slider that shows its value in a bubble above the thumb while it moves (dragging or
     arrow keys). `onchange` runs when the value is let go. -->
<script lang="ts">
  let {
    id,
    value,
    min = 0,
    max = 100,
    unit = '%',
    label,
    onchange,
  }: { id?: string; value: number; min?: number; max?: number; unit?: string; label?: string; onchange: (v: number) => void } = $props();

  // The value under the thumb while it moves; the saved value otherwise.
  let live = $state<number | undefined>(undefined);
  let dragging = $state(false);
  let keyed = $state(false);
  let keyTimer: ReturnType<typeof setTimeout> | undefined;
  const shown = $derived(live ?? value);
  const frac = $derived(max > min ? (shown - min) / (max - min) : 0);

  function input(v: number) {
    live = v;
    if (!dragging) {
      keyed = true;
      clearTimeout(keyTimer);
      keyTimer = setTimeout(() => (keyed = false), 900);
    }
  }
  function commit(v: number) {
    onchange(v);
    live = undefined;
  }
</script>

<div class="slider">
  <input
    {id}
    type="range"
    {min}
    {max}
    {value}
    aria-label={label}
    aria-valuetext={`${shown}${unit}`}
    onpointerdown={() => (dragging = true)}
    onpointerup={() => (dragging = false)}
    onpointercancel={() => (dragging = false)}
    onblur={() => (dragging = keyed = false)}
    oninput={(e) => input(+e.currentTarget.value)}
    onchange={(e) => commit(+e.currentTarget.value)} />
  {#if dragging || keyed}
    <output class="bubble t-mono" for={id} style:--frac={frac}>{shown}{unit}</output>
  {/if}
</div>

<style>
  .slider {
    position: relative;
    width: 100%;
  }
  input {
    width: 100%;
    margin: 0;
    accent-color: var(--color-accent-fill);
  }
  /* Centred over the thumb (about 16px wide in Chromium and WebKit). */
  .bubble {
    position: absolute;
    bottom: calc(100% + 6px);
    left: calc(8px + var(--frac) * (100% - 16px));
    transform: translateX(-50%);
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--color-raised);
    color: var(--color-text-1);
    box-shadow: var(--shadow-popover);
    font-size: var(--type-small-size);
    white-space: nowrap;
    pointer-events: none;
  }
</style>
