<!-- A free-text name with suggestion chips (OBS scenes and inputs): click a chip or type any name. -->
<script lang="ts">
  import TextField from '../ui/TextField.svelte';

  let {
    value,
    suggestions,
    onchange,
    label,
    placeholder,
    live,
  }: {
    value: string;
    suggestions: string[];
    /** The trimmed name, on a chip click or when the field is committed. */
    onchange: (name: string) => void;
    label: string;
    placeholder?: string;
    /** Marked as live (the program scene). */
    live?: string;
  } = $props();
</script>

{#if suggestions.length}
  <div class="chips" role="group" aria-label={label}>
    {#each suggestions as s (s)}
      <button type="button" class="pick" class:on={s === value} title={s === live ? 'Live now' : undefined} onclick={() => onchange(s)}>
        {#if s === live}<span class="dot" aria-hidden="true"></span>{/if}{s}
      </button>
    {/each}
  </div>
{/if}
<TextField size="sm" {value} {placeholder} aria-label={label} onchange={(e) => onchange(e.currentTarget.value.trim())} />

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .pick {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    height: var(--size-chip);
    padding: 0 9px;
    font: inherit;
    font-size: var(--type-chip-size);
    font-weight: var(--type-chip-weight);
    color: var(--color-text-1);
    background: var(--color-raised);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-chip);
    cursor: pointer;
  }
  .pick:hover {
    border-color: var(--color-border-2);
  }
  .pick.on {
    color: var(--color-accent);
    border-color: var(--color-accent);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--color-danger);
  }
</style>
