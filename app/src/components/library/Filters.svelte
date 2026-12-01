<!-- The library's filter column: search, then kind, needed module, category, source and state as checkboxes (S22). -->
<script lang="ts" module>
  import type { ModuleKind } from '../../lib/types';

  export type Kind = 'profile' | 'setup' | 'control' | 'integration';
  export interface LibraryFilters {
    kinds: Kind[];
    needs: ModuleKind[];
    categories: string[];
    states: ('installed' | 'available')[];
    sources: ('official' | 'community')[];
    query: string;
  }
  export const emptyFilters = (): LibraryFilters => ({ kinds: [], needs: [], categories: [], states: [], sources: [], query: '' });
  export const anyFilter = (f: LibraryFilters) => f.kinds.length + f.needs.length + f.categories.length + f.states.length + f.sources.length > 0 || !!f.query.trim();
</script>

<script lang="ts">
  import { ChevronDown, Search } from 'lucide-svelte';

  type Option = { value: string; label: string; count: number };
  let {
    filters,
    kinds,
    needs,
    categories,
    sources,
    states,
    onchange,
  }: {
    filters: LibraryFilters;
    kinds: Option[];
    needs: Option[];
    categories: Option[];
    sources: Option[];
    states: Option[];
    onchange: (f: LibraryFilters) => void;
  } = $props();

  type Group = 'kinds' | 'needs' | 'categories' | 'sources' | 'states';

  function toggle(key: Group, value: string) {
    const cur = filters[key] as string[];
    const next = cur.includes(value) ? cur.filter((v) => v !== value) : [...cur, value];
    onchange({ ...filters, [key]: next });
  }

  const groups = $derived<{ key: Group; title: string; options: Option[] }[]>([
    { key: 'kinds', title: 'Kind', options: kinds },
    { key: 'needs', title: 'Needs module', options: needs },
    { key: 'categories', title: 'Category', options: categories },
    { key: 'sources', title: 'Made by', options: sources },
    { key: 'states', title: 'State', options: states },
  ]);
  const active = $derived(filters.kinds.length + filters.needs.length + filters.categories.length + filters.sources.length + filters.states.length);
  /** Folded groups; a fold is a view preference, the selection stays. */
  let closed = $state<Partial<Record<Group, boolean>>>({});
</script>

<nav class="filters" aria-label="Library filters">
  <div class="search">
    <Search size={14} aria-hidden="true" />
    <input type="search" placeholder="Search the library" aria-label="Search the library" value={filters.query} oninput={(e) => onchange({ ...filters, query: e.currentTarget.value })} />
  </div>
  {#if anyFilter(filters)}
    <div class="summary">
      <span>{active ? `${active} filter${active === 1 ? '' : 's'} on` : 'Search on'}</span>
      <button type="button" class="link" onclick={() => onchange(emptyFilters())}>Clear</button>
    </div>
  {/if}
  {#each groups as g (g.key)}
    {#if g.options.length}
      {@const picked = (filters[g.key] as string[]).length}
      <fieldset>
        <legend>
          <button type="button" class="fold" aria-expanded={!closed[g.key]} onclick={() => (closed[g.key] = !closed[g.key])}>
            <span class="label">{g.title}</span>
            {#if picked}<span class="badge" aria-label="{picked} selected">{picked}</span>{/if}
            <span class="chev" class:shut={closed[g.key]}><ChevronDown size={13} /></span>
          </button>
        </legend>
        {#if !closed[g.key]}
          {#each g.options as o (o.value)}
            {@const on = (filters[g.key] as string[]).includes(o.value)}
            <label class="item" class:on class:none={!o.count && !on}>
              <input type="checkbox" checked={on} onchange={() => toggle(g.key, o.value)} />
              <span class="name">{o.label}</span>
              <span class="count">{o.count}</span>
            </label>
          {/each}
        {/if}
      </fieldset>
    {/if}
  {/each}
</nav>

<style>
  .filters {
    flex: 1;
    overflow-y: auto;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .search {
    position: relative;
    display: flex;
    align-items: center;
    color: var(--color-text-3);
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
    pointer-events: none;
  }
  .search input {
    width: 100%;
    min-width: 0;
    height: var(--size-control);
    padding: 0 10px 0 28px;
    font-family: var(--type-body-family);
    font-size: var(--type-body-size);
    color: var(--color-text-1);
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
    outline: none;
  }
  .search input:focus-visible,
  .fold:focus-visible,
  .link:focus-visible,
  .item input:focus-visible {
    outline: var(--focus-width) solid var(--focus-color);
    outline-offset: var(--focus-offset);
  }
  .summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    color: var(--color-text-2);
  }
  .link {
    padding: 0;
    font: inherit;
    font-weight: 500;
    color: var(--color-accent);
    background: none;
    border: 0;
    border-radius: var(--radius-sm, 4px);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  fieldset {
    display: flex;
    flex-direction: column;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    width: 100%;
    padding: 0;
  }
  .fold {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 26px;
    padding: 0;
    font: inherit;
    color: var(--color-text-3);
    background: none;
    border: 0;
    border-radius: var(--radius-sm, 4px);
    cursor: pointer;
  }
  .fold:hover {
    color: var(--color-text-1);
  }
  .label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .badge {
    display: inline-grid;
    place-items: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--color-text-1);
    background: var(--color-accent-soft);
    border-radius: var(--radius-pill, 999px);
  }
  .chev {
    display: flex;
    margin-left: auto;
    transition: transform var(--motion-fast);
  }
  .chev.shut {
    transform: rotate(-90deg);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    font-size: 12.5px;
    color: var(--idle-item-fg);
    cursor: pointer;
  }
  .item:hover,
  .item.on {
    color: var(--color-text-1);
  }
  .item.none {
    color: var(--color-text-3);
  }
  .item input {
    margin: 0;
    accent-color: var(--color-accent-fill);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    margin-left: auto;
    font-family: var(--type-mono-family);
    font-size: 11px;
    color: var(--color-text-3);
  }
</style>
