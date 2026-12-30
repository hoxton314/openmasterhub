<!-- Key N: its face, then Press and Release. Inherited, pinned and claimed keys explain who provides
     them first and are read-only until overridden or unlocked. -->
<script lang="ts">
  import { tick } from 'svelte';
  import { reservesPress } from '../../lib/agentSession';
  import { ArrowDown, ArrowUp, Clock } from 'lucide-svelte';
  import { currentPage, currentProfile, displayKey, edit, editor, hasCapability, hub, isEditingLive, keyMut } from '../../lib/hub.svelte';
  import type { ControlRef } from '../../lib/model/precedence';
  import { LONG_PRESS_MS, type KeyConfig } from '../../lib/types';
  import Field from '../ui/Field.svelte';
  import InspectorSection from '../ui/InspectorSection.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import { describe } from '../../lib/hub.svelte';
  import ControlFooter from './ControlFooter.svelte';
  import { KEY_COLS, KEY_ROWS, fits, hiddenBy, isMerged, keyAt, spanOf } from '../../lib/merge';
  import { baseConfig, ownerFor, pinnedMut } from './control.svelte';
  import FaceEditor from './FaceEditor.svelte';
  import Hint from './Hint.svelte';
  import OwnerNotice from './OwnerNotice.svelte';
  import StateEditor from './StateEditor.svelte';
  import Trigger from './Trigger.svelte';
  import { faceTurn } from './turn';

  let { index }: { index: number } = $props();
  const ctl: ControlRef = $derived({ kind: 'key', index });
  const page = $derived(currentPage());
  const owner = $derived(ownerFor(ctl));
  // Under a merged key, that key: its own `index` may be another.
  const own = $derived(keyAt(page?.key, index));
  let unlocked = $state(false);

  const shown = $derived<KeyConfig | undefined>(
    owner.kind === 'pinned' ? owner.pinned : owner.kind === 'base' ? (baseConfig(owner, ctl) as KeyConfig | undefined) : own,
  );
  const readonly = $derived(owner.kind === 'base' || ((owner.kind === 'pinned' || owner.kind === 'claim') && !unlocked));
  const at = $derived(shown?.index ?? index);
  const mut = (c: Parameters<typeof keyMut>[0]) => (owner.kind === 'pinned' ? (pinnedMut(c, index) ?? keyMut(c, at)) : keyMut(c, at));
  // The keypad picked on the canvas, else the first.
  const keypad = $derived(hub.modules.find((m) => m.serial === editor.module && m.kind === 'keypad') ?? hub.modules.find((m) => m.kind === 'keypad'));
  const serial = $derived(keypad?.serial ?? '');
  // A keypad turned 180° shows config key n on hardware key 14 - n.
  const picture = (n: number) => (isEditingLive() ? hub.displays[displayKey(serial, n)] : undefined);
  const live = $derived.by(() => {
    const flipped = keypad?.key_turn === 180;
    if (!merged) return picture(flipped ? 14 - index : index);
    const [w, h] = span;
    const first = flipped ? 14 - (at + (w - 1) + KEY_COLS * (h - 1)) : at;
    return Array.from({ length: w * h }, (_, i) => picture(first + (i % w) + KEY_COLS * Math.floor(i / w)));
  });
  const turn = $derived(faceTurn('keypad', serial));

  // ─── size: one key over several ───
  const span = $derived(spanOf(shown));
  const merged = $derived(isMerged(shown));
  const layer = $derived(owner.kind === 'pinned' ? hub.config.pinned : page?.key);
  const hidden = $derived(owner.kind === 'base' || !shown ? [] : hiddenBy(layer, shown));
  const sizes = $derived(hasCapability('merged_keys'));
  /** Width, then height, as the user sees the keypad. */
  const sides = $derived<(0 | 1)[]>(turn % 180 === 90 ? [1, 0] : [0, 1]);
  const corner = $derived(({ 90: 'top right', 180: 'bottom right', 270: 'bottom left' } as Record<number, string>)[turn] ?? 'top left');
  /** Sizes along one side of the keypad as built (0 columns, 1 rows); taken or missing keys are off. */
  const choices = (side: 0 | 1) =>
    Array.from({ length: side ? KEY_ROWS : KEY_COLS }, (_, i) => {
      const want: [number, number] = side ? [span[0], i + 1] : [i + 1, span[1]];
      return { value: i + 1, label: String(i + 1), disabled: !fits(layer, at, want) };
    });
  let sizeEl: HTMLElement | undefined = $state();
  async function resize(side: 0 | 1, n: number) {
    const top = sizeEl?.getBoundingClientRect().top ?? 0;
    const next: [number, number] = side ? [span[0], n] : [n, span[1]];
    edit((c) => (mut(c).span = next[0] * next[1] > 1 ? next : undefined), { label: 'resize key' });
    // The preview above grows and shrinks with it: keep the buttons under the pointer.
    await tick();
    const scroller = sizeEl?.closest('.scroll');
    if (sizeEl && scroller) scroller.scrollTop += sizeEl.getBoundingClientRect().top - top;
  }
  const underneath = $derived(owner.kind === 'claim' && !unlocked);
  let open = $state<string | null>(null);
  const longPress = $derived(hasCapability('key_long_press'));
  const noun = $derived(`Key ${at + 1}`);
</script>

<OwnerNotice {owner} {ctl} label={noun} {unlocked} onunlock={(on) => (unlocked = on)} />

{#if underneath}
  <InspectorSection title="Your key underneath">
    <div class="under">
      {#if own}
        <span class="tile" style:background={own.background} style:color={own.text_color}>{[...(own.label ?? '·')][0]}</span>
        <div class="what">
          <span class="t-body name">{own.label ?? 'No label'}</span>
          <span class="t-small muted">Press: {own.press ? describe(own.press) : 'nothing'}</span>
        </div>
      {:else}
        <span class="t-small muted">You have not set this key in {currentProfile()?.name}.</span>
      {/if}
    </div>
  </InspectorSection>
{:else}
  <FaceEditor
    face={shown ?? {}}
    {live}
    liveTurn={turn}
    {span}
    {readonly}
    caption={noun}
    onchange={(f) => edit((c) => f(mut(c)), { label: 'edit key face', coalesce: `face:key${at}` })}
  />
  {#if sizes || merged}
    <InspectorSection title="Size">
      <div class="size" bind:this={sizeEl}>
        {#each sides as side, i (side)}
          <Field label={i ? 'Height' : 'Width'} id={null}>
            <Segmented full label={i ? 'Height in keys' : 'Width in keys'} value={span[side]} disabled={readonly || !sizes} onchange={(n) => resize(side, n)} options={choices(side)} />
          </Field>
        {/each}
      </div>
      {#if merged}
        <Hint>One picture over {span[0] * span[1]} keys; pressing any of them runs the actions below.</Hint>
      {:else}
        <Hint>Make several keys one: start from the {corner} one.</Hint>
      {/if}
      {#if hidden.length}<Hint>Hidden underneath: {hidden.length > 1 ? 'keys' : 'key'} {hidden.map((k) => k.index + 1).join(', ')}. Back when this key is smaller.</Hint>{/if}
    </InspectorSection>
  {/if}
  <StateEditor
    face={shown ?? {}}
    state={shown ?? {}}
    action={shown?.press}
    {live}
    liveTurn={turn}
    {span}
    {readonly}
    onchange={(f) => edit((c) => f(mut(c)), { label: 'edit key second look', coalesce: `state:key${at}` })}
  />
  <InspectorSection title="When pressed and released">
    <div class="triggers">
      {#if reservesPress(shown)}
        <Hint>Turn off “Press to open the displayed session” to assign press actions.</Hint>
      {:else}
        <Trigger id="press" label="Press" icon={ArrowDown} value={shown?.press} bind:open {readonly} set={(c, a) => (mut(c).press = a)} />
        <Trigger id="release" label="Release" icon={ArrowUp} value={shown?.release} bind:open {readonly} set={(c, a) => (mut(c).release = a)} />
        {#if longPress || shown?.long_press}
          <Trigger id="long" label="Long-press" icon={Clock} value={shown?.long_press} bind:open {readonly} set={(c, a) => (mut(c).long_press = a)} />
        {/if}
      {/if}
    </div>
    {#if !longPress}
      <Hint warn>Long-press needs a newer service.</Hint>
    {:else if shown?.long_press}
      <Hint>Held for {hub.config.long_press_ms ?? LONG_PRESS_MS} ms (set in Global). Press and Release run when the key comes up sooner.</Hint>
    {/if}
  </InspectorSection>
  {#if !readonly}<ControlFooter {ctl} label={noun} disabled={owner.kind === 'pinned'} />{/if}
{/if}

<style>
  .triggers {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
    min-width: 0;
  }
  .size {
    display: grid;
    gap: 10px;
  }
  .under {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .tile {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    flex: none;
    font-weight: 600;
    color: var(--hub-key-text);
    background: var(--hub-key);
    border-radius: var(--hub-key-radius);
    box-shadow: var(--hub-preview-frame);
  }
  .what {
    display: grid;
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
</style>
