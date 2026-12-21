<!-- hox-commander actions: the verb, then only the fields it takes. Projects and machines are free
     text with suggestions from the hub (`hoxc_info`). Incomplete actions make no action yet. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { invoke } from '../../lib/backend';
  import { HOXC_AGENTS, HOXC_MAX_TEXT, HOXC_VERBS, hoxcClean, hoxcFields, hoxcInitial, hoxcProblem, searchNames } from '../../lib/hoxc';
  import type { Action, HoxcAction, HoxcAgent, HoxcInfo, HoxcVerb } from '../../lib/types';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import TextField from '../ui/TextField.svelte';
  import Hint from './Hint.svelte';
  import HoxcHint from './HoxcHint.svelte';
  import NamePicker from './NamePicker.svelte';

  let { value, onchange }: { value: Action | undefined; onchange: (a: Action | undefined) => void } = $props();

  const hx = $derived(value && 'hoxc' in value ? value.hoxc : undefined);
  // Local, so a verb whose required fields are still empty stays shown.
  let draft = $state<HoxcAction>(untrack(() => hx ?? { do: 'open' }));
  $effect(() => {
    if (hx) draft = hx;
  });
  const fields = $derived(hoxcFields(draft.do));
  const problem = $derived(hoxcProblem(draft));

  let info = $state<HoxcInfo | undefined>();
  $effect(() => {
    invoke<HoxcInfo>('hoxc_info').then((i) => (info = i)).catch(() => {});
  });

  type Which = 'bound' | 'attention' | 'id';
  const whichOf = (a: HoxcAction): Which => (a.session === undefined ? 'bound' : a.session === 'attention' ? 'attention' : 'id');
  // Local too, so "By id" stays chosen while the id is still empty.
  let which = $state<Which>(untrack(() => whichOf(draft)));
  let sessionId = $state(untrack(() => (which === 'id' ? (draft.session ?? '') : '')));
  $effect(() => {
    if (hx) which = whichOf(hx);
  });
  const missingId = $derived(fields.session && which === 'id' && !sessionId);

  /** Keep the draft; emit it once the service would take it, else no action. */
  function emit(a: HoxcAction) {
    const session = which === 'bound' ? undefined : which === 'attention' ? 'attention' : sessionId || undefined;
    draft = hoxcClean({ ...a, session: hoxcFields(a.do).session ? session : undefined });
    onchange(hoxcProblem(draft) || missingId ? undefined : { hoxc: draft });
  }
  const set = (patch: Partial<HoxcAction>) => emit({ ...draft, ...patch });
  const setVerb = (v: HoxcVerb) => emit(hoxcInitial(v, draft));
  function setWhich(w: Which) {
    which = w;
    emit(draft);
  }

  const textLength = $derived([...(draft.text ?? '')].length);
</script>

<div class="hoxc">
  <Select label="hox-commander action" value={draft.do} onchange={setVerb} options={HOXC_VERBS.map((v) => ({ value: v.verb, label: v.label }))} />

  {#if fields.session}
    <Segmented
      full
      label="Which session"
      value={which}
      onchange={setWhich}
      options={[{ value: 'bound', label: 'Shown here' }, { value: 'attention', label: 'Needs you' }, { value: 'id', label: 'By id' }]}
    />
    {#if which === 'id'}
      <TextField
        size="sm"
        mono
        aria-label="Session id"
        value={sessionId}
        placeholder="Session id"
        onchange={(e) => {
          sessionId = e.currentTarget.value.trim();
          emit(draft);
        }}
      />
    {:else if which === 'bound'}
      <Hint>The session shown on this key or the dial (a hoxc session widget), else the first that needs you.</Hint>
    {:else}
      <Hint>The first session waiting for a permission, a question or a usage limit.</Hint>
    {/if}
  {/if}

  {#if fields.project}
    <span class="t-label">Project</span>
    <NamePicker label="Project" value={draft.project ?? ''} suggestions={searchNames(info?.projects ?? [], '')} placeholder="my-project" onchange={(n) => set({ project: n })} />
  {/if}
  {#if fields.machine}
    <span class="t-label">Machine{fields.machine === 'optional' ? ' (optional)' : ''}</span>
    <NamePicker label="Machine" value={draft.machine ?? ''} suggestions={searchNames(info?.machines ?? [], '')} placeholder={fields.machine === 'optional' ? "The project's default" : 'workstation'} onchange={(n) => set({ machine: n })} />
  {/if}
  {#if fields.agent}
    <div class="two">
      <Select
        label="Agent"
        size="sm"
        value={draft.agent ?? ''}
        onchange={(a) => set({ agent: (a || undefined) as HoxcAgent | undefined })}
        options={[{ value: '', label: 'Default' }, ...HOXC_AGENTS.map((a) => ({ value: a, label: a }))]}
      />
      <TextField label="Model (optional)" size="sm" mono value={draft.model ?? ''} placeholder="Default" onchange={(e) => set({ model: e.currentTarget.value })} />
    </div>
  {/if}
  {#if fields.text}
    <label class="t-label" for="hoxc-text">{draft.do === 'new' ? 'First message (optional)' : 'Message'}</label>
    <textarea
      id="hoxc-text"
      class="text"
      rows="3"
      maxlength={HOXC_MAX_TEXT}
      value={draft.text ?? ''}
      placeholder={draft.do === 'new' ? 'Run the tests' : 'continue'}
      oninput={(e) => set({ text: e.currentTarget.value })}
    ></textarea>
    {#if textLength > HOXC_MAX_TEXT - 200}<Hint warn={textLength > HOXC_MAX_TEXT}>{textLength} of {HOXC_MAX_TEXT} characters</Hint>{/if}
  {/if}

  {#if draft.do === 'next' || draft.do === 'prev'}<Hint>Scrolls the hoxc session keys a page. An unbound dial turn on a hoxc session dial scrolls on its own.</Hint>
  {:else if draft.do === 'allow' || draft.do === 'deny'}<Hint>Answers the session's oldest permission prompt.</Hint>
  {:else if draft.do === 'switch' || draft.do === 'wait'}<Hint>For a session stopped at its usage limit: {draft.do === 'switch' ? 'go on with the next account' : 'wait until the limit resets'}.</Hint>
  {:else if draft.do === 'review'}<Hint>Shows the prompts you dismissed from the keypad again.</Hint>
  {:else if draft.do === 'open'}<Hint>Opens the session in the hox-commander app, or the browser.</Hint>{/if}

  {#if problem || missingId}<Hint warn>{problem ?? 'Type the session id'}; the action is saved once it is complete.</Hint>{/if}
  <HoxcHint {info} />
</div>

<style>
  .hoxc {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: 10px;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .text {
    width: 100%;
    padding: 8px 10px;
    resize: vertical;
    font-family: var(--type-body-family);
    font-size: var(--type-body-size);
    line-height: 1.45;
    color: var(--color-text-1);
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
    outline: none;
    user-select: text;
  }
  .text:focus {
    border-color: var(--color-accent);
  }
</style>
