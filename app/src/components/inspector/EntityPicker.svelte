<!-- A Home Assistant entity id: type an id or search by name; matching entities show as chips with their state. -->
<script lang="ts">
  import { resolveEntity, searchEntities } from '../../lib/homeassistant';
  import type { HaEntity } from '../../lib/types';
  import TextField from '../ui/TextField.svelte';

  let {
    value,
    entities,
    domains,
    onchange,
    label = 'Entity',
    placeholder = 'light.desk',
  }: {
    value: string;
    entities: HaEntity[];
    /** Offered first, and listed before anything is typed. */
    domains?: string[];
    /** The trimmed id, on a chip click or when the field is committed. */
    onchange: (id: string) => void;
    label?: string;
    placeholder?: string;
  } = $props();

  let query = $state('');
  let input: HTMLInputElement | undefined;
  const current = $derived(entities.find((e) => e.id === value));
  const matches = $derived(searchEntities(entities, query, domains, 12).filter((e) => e.id !== value));
  /** Typed text that is not an entity yet: say so instead of saving it. */
  let unmatched = $state(false);

  function pick(id: string) {
    if (input) input.value = id;
    query = '';
    unmatched = false;
    onchange(id);
  }

  const resolve = (text: string) => resolveEntity(entities, text, domains);
</script>

<TextField
  size="sm"
  mono
  {value}
  {placeholder}
  aria-label={label}
  onfocus={(e) => (input = e.currentTarget)}
  oninput={(e) => {
    input = e.currentTarget;
    query = e.currentTarget.value;
    unmatched = false;
  }}
  onkeydown={(e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const id = resolve(e.currentTarget.value);
    if (id !== undefined) pick(id);
    else unmatched = true;
  }}
  onchange={(e) => {
    // Leaving the field: keep a resolved entity, else keep the text and the suggestions.
    const id = resolve(e.currentTarget.value);
    if (id !== undefined) pick(id);
    else unmatched = true;
  }}
/>
{#if unmatched}<span class="t-small warn">No single entity matches; pick one below or type its full id.</span>
{:else if current}<span class="t-small muted">{current.name ?? current.id} · {current.state}</span>{/if}
{#if matches.length}
  <div class="chips" role="group" aria-label="{label} suggestions">
    {#each matches as e (e.id)}
      <button type="button" class="pick" title="{e.id} · {e.state}" onmousedown={(ev) => ev.preventDefault()} onclick={() => pick(e.id)}>
        <span class="name">{e.name ?? e.id}</span><span class="state">{e.state}</span>
      </button>
    {/each}
  </div>
{/if}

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
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    color: var(--color-text-3);
  }
  .muted {
    color: var(--color-text-3);
  }
  .warn {
    color: var(--color-warning);
  }
</style>
