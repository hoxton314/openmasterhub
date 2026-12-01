<!-- A control template as one 48 px row of the list (Lib-Anatomy): module tile, name and module on
  one baseline, the byline in a fixed slot so credits align down the list, and Use (S22). -->
<script lang="ts">
  import { Activity, CircleDot, Grid2x2, SlidersVertical, Volume2 } from 'lucide-svelte';
  import type { Author } from '../../lib/templates';
  import type { ModuleKind } from '../../lib/types';
  import Button from '../ui/Button.svelte';
  import type { Icon } from '../ui/icon';
  import Byline from './Byline.svelte';

  let { title, module, label, author, onuse }: { title: string; module?: ModuleKind; label: string; author?: Author; onuse: () => void } = $props();

  const ICON: Partial<Record<ModuleKind, Icon>> = { fader: SlidersVertical, dial: CircleDot, knob: Volume2, roller: Activity, keypad: Grid2x2 };
  const Ic = $derived((module && ICON[module]) || Grid2x2);
</script>

<div class="row">
  <span class="ic" aria-hidden="true"><Ic size={15} /></span>
  <div class="text">
    <b>{title}</b>
    <span class="label">{label}</span>
  </div>
  <div class="by"><Byline {author} max={180} /></div>
  <Button size="sm" onclick={onuse} aria-label="Use {title}">Use</Button>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 48px;
    padding: 0 12px;
    border-bottom: 1px solid var(--color-border);
  }
  .row:last-child {
    border-bottom: 0;
  }
  .ic {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 28px;
    color: var(--color-text-2);
    background: var(--color-raised);
    border-radius: var(--radius-control);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  b {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--color-text-1);
  }
  .label {
    font-size: 12px;
    white-space: nowrap;
    color: var(--color-text-2);
  }
  .by {
    flex: 0 1 280px;
    min-width: 0;
  }
</style>
