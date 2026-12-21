<!-- hox-commander widgets: a session slot with its filters, an account's usage limit, or a machine.
     Names are free text with suggestions from the hub (`hoxc_info`). -->
<script lang="ts">
  import { hasPressBinding, type SessionControl } from '../../lib/agentSession';
  import { invoke } from '../../lib/backend';
  import { HOXC_AGENTS, HOXC_BUCKETS, HOXC_VIEWS, searchNames, updateHoxcSession, updateHoxcUsage } from '../../lib/hoxc';
  import type { HoxcAgent, HoxcInfo, Widget } from '../../lib/types';
  import NumberField from '../ui/NumberField.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import Hint from './Hint.svelte';
  import HoxcHint from './HoxcHint.svelte';
  import NamePicker from './NamePicker.svelte';

  type HoxcWidget = Extract<Widget, { kind: 'hoxc_session' | 'hoxc_usage' | 'hoxc_machine' }>;
  let { widget, control, round, onchange }: { widget: HoxcWidget; control: SessionControl; round: boolean; onchange: (w: HoxcWidget) => void } = $props();

  let info = $state<HoxcInfo | undefined>();
  $effect(() => {
    invoke<HoxcInfo>('hoxc_info').then((i) => (info = i)).catch(() => {});
  });
  const bound = $derived(hasPressBinding(control));
</script>

{#if widget.kind === 'hoxc_session'}
  {@const w = widget}
  <Select label="Shows" size="sm" value={w.view ?? 'active'} onchange={(view) => onchange(updateHoxcSession(w, { view }))} options={HOXC_VIEWS.map((v) => ({ value: v.value, label: v.label }))} />
  <Hint>{HOXC_VIEWS.find((v) => v.value === (w.view ?? 'active'))?.desc}.</Hint>
  <NumberField label="Position" min={1} max={256} value={(w.slot ?? 0) + 1} onchange={(n) => onchange(updateHoxcSession(w, { slot: (n ?? 1) - 1 }))} />
  <span class="t-label">Machine (optional)</span>
  <NamePicker label="Machine" value={w.machine ?? ''} suggestions={searchNames(info?.machines ?? [], '')} placeholder="Any machine" onchange={(machine) => onchange(updateHoxcSession(w, { machine }))} />
  <span class="t-label">Project (optional)</span>
  <NamePicker label="Project" value={w.project ?? ''} suggestions={searchNames(info?.projects ?? [], '')} placeholder="Any project" onchange={(project) => onchange(updateHoxcSession(w, { project }))} />
  <Select
    label="Agent"
    size="sm"
    value={w.agent ?? ''}
    onchange={(a) => onchange(updateHoxcSession(w, { agent: (a || undefined) as HoxcAgent | undefined }))}
    options={[{ value: '', label: 'Any agent' }, ...HOXC_AGENTS.map((a) => ({ value: a, label: a }))]}
  />
  {#if bound}
    <Hint>Press runs this {round ? 'dial' : 'key'}'s own actions. hox-commander actions without a session act on the session shown here.</Hint>
  {:else}
    <Hint>Press opens the session shown. Add hox-commander actions (Allow, Send message, ...) to answer it from here instead.</Hint>
  {/if}
  {#if round}
    <Hint>{control.cw || control.ccw ? 'Clear both turn actions to scroll through the sessions.' : 'Turn the dial to scroll through the sessions.'}</Hint>
  {/if}
{:else if widget.kind === 'hoxc_usage'}
  {@const w = widget}
  <Segmented full label="Limit window" value={w.bucket ?? 'five_hour'} onchange={(bucket) => onchange(updateHoxcUsage(w, { bucket }))} options={HOXC_BUCKETS} />
  <span class="t-label">Account (optional)</span>
  <NamePicker label="Account" value={w.account ?? ''} suggestions={searchNames(info?.accounts ?? [], '')} placeholder="The first Claude account" onchange={(account) => onchange(updateHoxcUsage(w, { account }))} />
  <Hint>How much of the limit is used, and when it resets.</Hint>
{:else}
  {@const w = widget}
  <span class="t-label">Machine</span>
  <NamePicker label="Machine" value={w.machine} suggestions={searchNames(info?.machines ?? [], '')} placeholder="workstation" onchange={(machine) => onchange({ ...w, machine })} />
  <Hint warn={!w.machine}>{w.machine ? 'Lights up while the runner is online, amber while it wakes. Pair it with Wake machine.' : 'Name the machine to show.'}</Hint>
{/if}
<HoxcHint {info} />
