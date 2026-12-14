<!-- Picks a built-in icon for a face: a button with the current one, opening a searchable grid. -->
<script lang="ts">
  import { X } from 'lucide-svelte';
  import { iconSvg, searchIcons } from '../../lib/icons';
  import Button from '../ui/Button.svelte';
  import Popover from '../ui/Popover.svelte';

  let { value, onchange }: { value: string | undefined; onchange: (v: string | undefined) => void } = $props();

  let open = $state(false);
  let query = $state('');
  const found = $derived(searchIcons(query));
</script>

<Popover bind:open width={264} label="Icon">
  {#snippet trigger({ toggle, attrs })}
    <button type="button" class="field" {...attrs} aria-label="Icon: {value ?? 'none'}" onclick={toggle}>
      {#if value}<span class="glyph">{@html iconSvg(value)}</span>{/if}
      <span class="t-body name">{value ?? 'No icon'}</span>
    </button>
  {/snippet}
  {#snippet children({ close })}
    <div class="picker">
      <input class="search" bind:value={query} placeholder="Search icons" aria-label="Search icons" spellcheck="false" />
      <div class="grid">
        {#each found as n (n)}
          <button type="button" class="icon" class:on={n === value} title={n} aria-label={n} onclick={() => { onchange(n); close(); }}>{@html iconSvg(n)}</button>
        {/each}
      </div>
      {#if !found.length}<span class="t-small muted">No icon matches.</span>{/if}
      {#if value}
        <Button variant="ghost" size="sm" icon={X} onclick={() => { onchange(undefined); close(); }}>Remove icon</Button>
      {/if}
    </div>
  {/snippet}
</Popover>

<style>
  .field {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: var(--size-control);
    padding: 0 8px;
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
    color: var(--color-text-1);
    cursor: pointer;
  }
  .field:hover {
    border-color: var(--color-border-2);
  }
  .glyph {
    flex: none;
    width: 16px;
    height: 16px;
  }
  .picker {
    display: grid;
    gap: 8px;
    padding: 8px;
  }
  .search {
    height: var(--size-control-sm);
    padding: 0 8px;
    color: var(--color-text-1);
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
    outline: none;
    user-select: text;
  }
  .search:focus {
    border-color: var(--color-accent);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 2px;
    max-height: 224px;
    overflow-y: auto;
  }
  .icon {
    width: 28px;
    height: 28px;
    padding: 5px;
    background: none;
    border: 0;
    border-radius: var(--radius-xs);
    color: var(--color-text-1);
    cursor: pointer;
  }
  .icon:hover {
    background: var(--color-sunken);
  }
  .icon.on {
    box-shadow: 0 0 0 2px var(--color-accent);
  }
</style>
