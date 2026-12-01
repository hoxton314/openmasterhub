<!-- A template in the Library grid (Lib-Anatomy): six rows shared across the grid row through
  subgrid (preview, title, description, chips, notices, byline), so neighbours line up whatever
  their text length. The title is the card's main action and covers the card; the credit sits
  above it as a second focus stop. -->
<script lang="ts">
  import { CircleCheck, Terminal, TriangleAlert } from 'lucide-svelte';
  import type { Snippet } from 'svelte';
  import type { Author } from '../../lib/templates';
  import Chip from '../ui/Chip.svelte';
  import Byline from './Byline.svelte';
  import CommunityRibbon from './CommunityRibbon.svelte';

  let {
    title,
    description,
    modules = [],
    installed,
    commands = 0,
    warning,
    author,
    onopen,
    preview,
  }: { title: string; description?: string; modules?: string[]; installed?: string; commands?: number; warning?: string; author?: Author; onopen: () => void; preview?: Snippet } = $props();

  const SHOWN = 3;
</script>

<article class="card">
  <div class="well" aria-hidden="true">{@render preview?.()}</div>
  <h3><button type="button" class="title" onclick={onopen}><span>{title}</span></button></h3>
  <p class="desc">{description}</p>
  <div class="chips">
    {#each modules.slice(0, SHOWN) as m}<Chip icon={null}>{m}</Chip>{/each}
    {#if modules.length > SHOWN}<Chip icon={null} title={modules.slice(SHOWN).join(', ')}>+{modules.length - SHOWN}</Chip>{/if}
  </div>
  <div class="notices">
    {#if installed}<span class="notice ok"><CircleCheck size={13} /><span>{installed}</span></span>{/if}
    {#if commands}<span class="notice cmd"><Terminal size={13} /><span>Runs {commands} command{commands === 1 ? '' : 's'} when keys are pressed</span></span>{/if}
    {#if warning}<span class="notice warn"><TriangleAlert size={13} /><span>{warning}</span></span>{/if}
  </div>
  <Byline {author} tag={false} />
  <CommunityRibbon {author} />
</article>

<style>
  .card {
    position: relative;
    grid-row: span 6;
    display: grid;
    grid-template-rows: subgrid;
    min-width: 0;
    /* Rows inside a card are 8 apart, cards 12. */
    margin-bottom: 4px;
    padding: 12px;
    background: var(--color-surface);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    transition:
      border-color var(--motion-fast),
      transform var(--motion-fast),
      box-shadow var(--motion-fast);
  }
  .card:hover {
    border-color: var(--color-border-2);
    transform: translateY(-1px);
    box-shadow: var(--shadow-popover);
  }
  .card:has(.title:focus-visible) {
    outline: var(--focus-width) solid var(--focus-color);
    outline-offset: var(--focus-offset);
  }
  .well {
    display: grid;
    place-items: center;
    height: 112px;
    overflow: hidden;
    background: var(--color-canvas);
    border-radius: var(--radius-well, 8px);
  }
  h3,
  p {
    margin: 0;
    min-width: 0;
  }
  .title {
    display: block;
    width: 100%;
    padding: 0;
    font: inherit;
    font-size: 14px;
    font-weight: 600;
    line-height: 1.3;
    text-align: left;
    color: var(--color-text-1);
    background: none;
    border: 0;
    outline: none;
    cursor: pointer;
  }
  /* The title's hit area is the whole card. */
  .title::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }
  .title span,
  .desc {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }
  .desc {
    font-size: 12px;
    line-height: 1.45;
    color: var(--color-text-2);
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    min-height: 22px;
    overflow: hidden;
  }
  .notices {
    display: flex;
    flex-direction: column;
    gap: 4px;
    align-self: start;
  }
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    font-size: 12px;
    color: var(--color-text-2);
  }
  .notice :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .ok :global(svg) {
    color: var(--color-success);
  }
  .cmd :global(svg) {
    color: var(--color-text-1);
  }
  .warn :global(svg) {
    color: var(--color-warning);
  }
</style>
