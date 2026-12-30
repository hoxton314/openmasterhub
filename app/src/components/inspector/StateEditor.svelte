<!-- A second look for a key or the dial: while a condition holds (muted, OBS, a command), the
     fields set here replace the face's own. -->
<script lang="ts">
  import { describeCondition, suggestCondition } from '../../lib/conditions';
  import { hasCapability } from '../../lib/hub.svelte';
  import type { SessionControl } from '../../lib/agentSession';
  import type { Action, Condition, FaceState } from '../../lib/types';
  import InspectorSection from '../ui/InspectorSection.svelte';
  import ConditionEditor from './ConditionEditor.svelte';
  import FaceEditor from './FaceEditor.svelte';
  import Hint from './Hint.svelte';

  let {
    face,
    state,
    action,
    round = false,
    readonly = false,
    live,
    liveTurn = 0,
    span,
    onchange,
  }: {
    /** The face's normal look. */
    face: SessionControl;
    state: FaceState;
    /** The press action, to suggest a condition from (a mute key watches its own target). */
    action?: Action;
    round?: boolean;
    readonly?: boolean;
    /** The picture on the device now, as for the face. */
    live?: string | (string | undefined)[];
    liveTurn?: number;
    span?: [number, number];
    onchange: (f: (s: FaceState) => void) => void;
  } = $props();

  const supported = $derived(hasCapability('conditions'));
  const suggestion = $derived(suggestCondition(action));
  // What the face looks like while on: the active fields over the normal ones.
  // As the service does: an icon of its own takes the place of the picture underneath.
  const merged = $derived<SessionControl>({ ...face, ...(state.active?.icon ? { image: undefined } : {}), ...Object.fromEntries(Object.entries(state.active ?? {}).filter(([, v]) => v !== undefined)) });

  function setWhen(c: Condition | undefined) {
    onchange((s) => {
      s.when = c;
      if (!c) s.active = undefined;
    });
  }
</script>

{#if supported || state.when}
  <InspectorSection title="Second look">
    <fieldset class="body" disabled={readonly}>
      <ConditionEditor value={state.when} {suggestion} none="Never (one look)" onchange={setWhen} />
      {#if state.when}<Hint>{describeCondition(state.when)}, the fields set below replace the face above.</Hint>{/if}
      {#if !state.when && suggestion}
        <Hint>Tip: {describeCondition(suggestion).toLowerCase()} fits this {round ? 'dial' : 'key'}'s action.</Hint>
      {/if}
      {#if !supported}<Hint warn>Needs a newer service.</Hint>{/if}
    </fieldset>
  </InspectorSection>
  {#if state.when}
    <FaceEditor
      face={merged}
      {round}
      {readonly}
      {live}
      {liveTurn}
      {span}
      title="Face while on"
      onchange={(f) => onchange((s) => {
        s.active ??= {};
        f(s.active);
      })}
    />
  {/if}
{/if}

<style>
  .body {
    display: grid;
    gap: 10px;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .body:disabled {
    opacity: 0.6;
  }
</style>
