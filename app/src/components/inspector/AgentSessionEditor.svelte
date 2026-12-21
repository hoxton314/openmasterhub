<script lang="ts">
  import { hasCapability } from '../../lib/hub.svelte';
  import { hasPressBinding, updateSession, type SessionControl } from '../../lib/agentSession';
  import type { AgentSessionWidget } from '../../lib/types';
  import NumberField from '../ui/NumberField.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import TextField from '../ui/TextField.svelte';
  import Hint from './Hint.svelte';
  import ToggleRow from './ToggleRow.svelte';

  let { widget, control, round, onchange }: {
    widget: AgentSessionWidget;
    control: SessionControl;
    round: boolean;
    onchange: (widget: AgentSessionWidget) => void;
  } = $props();

  const bound = $derived(hasPressBinding(control));
  const set = (patch: Parameters<typeof updateSession>[1]) => onchange(updateSession(widget, patch));
</script>

<div class="filters">
  <TextField label="Provider" size="sm" placeholder="All providers" value={widget.provider ?? ''} onchange={(e) => set({ provider: e.currentTarget.value })} />
  <TextField label="Instance" size="sm" placeholder="All instances" value={widget.instance ?? ''} onchange={(e) => set({ instance: e.currentTarget.value })} />
</div>
{#if hasCapability('session_project_filter')}
  <TextField label="Project ID" size="sm" placeholder="All projects" value={widget.project_id ?? ''} onchange={(e) => set({ project_id: e.currentTarget.value })} />
{/if}
<Segmented full label="Session view" value={widget.view ?? 'all'} onchange={(view) => set({ view })}
  options={[{ value: 'all', label: 'All' }, { value: 'recent', label: 'Recent' }, { value: 'attention', label: 'Attention' }]} />
<NumberField label="Session position" min={1} max={256} value={(widget.slot ?? 0) + 1} onchange={(n) => set({ slot: (n ?? 1) - 1 })} />
{#if round}
  {#if control.cw || control.ccw}
    <Hint>Clear both turn actions to scroll through matching sessions.</Hint>
  {:else}
    <Hint>Turn the dial to scroll through matching sessions.</Hint>
  {/if}
{/if}
<ToggleRow label="Press to open the displayed session" checked={widget.navigate ?? false}
  disabled={bound && !widget.navigate} onchange={(navigate) => set({ navigate })} />
{#if bound}
  <Hint warn>Clear Press, Release and Long-press before enabling session navigation.</Hint>
{:else if widget.navigate}
  <Hint>Press opens only the session shown. If the slot is empty, nothing opens.</Hint>
{/if}

<style>
  .filters {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
</style>
