<!-- One integration card in the library grid (Lib-Anatomy): tile, title, subtitle and the status
  chip as one block; the byline and Open at the bottom. The title covers the card (S22). -->
<script lang="ts">
  import { ArrowRight, Gamepad2, Plug, Sparkles } from 'lucide-svelte';
  import type { IntegrationEntry, IntegrationState } from '../../lib/integrations.svelte';
  import Button from '../ui/Button.svelte';
  import Chip from '../ui/Chip.svelte';
  import { isCommunity } from '../../lib/templates';
  import Byline from './Byline.svelte';
  import CommunityRibbon from './CommunityRibbon.svelte';

  let { entry, onopen }: { entry: IntegrationEntry; onopen: () => void } = $props();

  const VARIANT: Record<IntegrationState, 'success' | 'warning' | 'danger' | 'off' | 'neutral'> = {
    checking: 'neutral',
    off: 'off',
    needs_setup: 'warning',
    on: 'success',
    running: 'success',
    bridge_down: 'warning',
    error: 'danger',
  };
  const Ic = $derived(entry.type === 'game' ? Gamepad2 : entry.type === 'claude' ? Sparkles : Plug);
</script>

<article class="card">
  <div class="top" class:marked={isCommunity(entry.author)}>
    <span class="tile" aria-hidden="true"><Ic size={20} /></span>
    <div class="text">
      <h3><button type="button" class="title" onclick={onopen}>{entry.title}</button></h3>
      <p class="sub" title={entry.subtitle}>{entry.subtitle}</p>
      <div class="state"><Chip variant={VARIANT[entry.state]}>{entry.stateLabel}</Chip></div>
    </div>
  </div>
  <div class="foot">
    <Byline author={entry.author} max={220} tag={false} />
    <span class="open"><Button variant="ghost" size="sm" iconRight={ArrowRight} tabindex={-1} aria-hidden="true" onclick={onopen}>Open</Button></span>
  </div>
  <CommunityRibbon author={entry.author} />
</article>

<style>
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 12px;
    min-width: 0;
    padding: 14px;
    background: var(--color-surface);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    transition: border-color var(--motion-fast);
  }
  .card:hover {
    border-color: var(--color-border-2);
  }
  .card:has(.title:focus-visible) {
    outline: var(--focus-width) solid var(--focus-color);
    outline-offset: var(--focus-offset);
  }
  .top {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }
  /* Room for the corner stripe. */
  .marked {
    padding-right: 44px;
  }
  .tile {
    display: grid;
    place-items: center;
    flex: none;
    width: 40px;
    height: 40px;
    color: var(--color-accent);
    background: var(--icon-tile-bg);
    border-radius: var(--radius-lg, 9px);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  h3,
  p {
    margin: 0;
  }
  .title {
    display: block;
    max-width: 100%;
    padding: 0;
    font: inherit;
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
    text-align: left;
    color: var(--color-text-1);
    background: none;
    border: 0;
    outline: none;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }
  .sub {
    font-size: 12px;
    color: var(--color-text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: flex;
    margin-top: 6px;
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }
  .foot > :global(.byline) {
    flex: 1;
  }
  .open {
    position: relative;
    z-index: 1;
    flex: none;
  }
</style>
