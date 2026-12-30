<!-- The face of a key or the dial: Design and On device previews, then Icon & label / Image / Widget. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { ImagePlus, X } from 'lucide-svelte';
  import { invoke, pickImage } from '../../lib/backend';
  import { hasCapability } from '../../lib/hub.svelte';
  import { OBS_SHOWS } from '../../lib/obs';
  import type { Face, HaInfo, ObsInfo, ObsShow, Widget } from '../../lib/types';
  import Button from '../ui/Button.svelte';
  import IconPicker from './IconPicker.svelte';
  import ColorField from '../ui/ColorField.svelte';
  import Field from '../ui/Field.svelte';
  import IconButton from '../ui/IconButton.svelte';
  import InspectorSection from '../ui/InspectorSection.svelte';
  import KeyFace from '../ui/KeyFace.svelte';
  import NumberField from '../ui/NumberField.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import TextField from '../ui/TextField.svelte';
  import { FACE_TEXT } from '../../lib/palette';
  import type { SessionControl } from '../../lib/agentSession';
  import AgentSessionEditor from './AgentSessionEditor.svelte';
  import Hint from './Hint.svelte';
  import EntityPicker from './EntityPicker.svelte';
  import HaHint from './HaHint.svelte';
  import NamePicker from './NamePicker.svelte';
  import ObsHint from './ObsHint.svelte';
  import ToggleRow from './ToggleRow.svelte';
  import { WIDGETS } from './widgets';

  let {
    face,
    live,
    liveTurn = 0,
    span = [1, 1],
    round = false,
    readonly = false,
    caption,
    title = 'Face',
    onchange,
  }: {
    face: SessionControl;
    /** The picture on the device now (only when this is the live profile). */
    live?: string | (string | undefined)[];
    liveTurn?: number;
    /** Columns and rows of a merged key; `live` then has a picture for each key, along the rows. */
    span?: [number, number];
    round?: boolean;
    /** Shown but not editable (inherited, pinned): the owner must be edited instead. */
    readonly?: boolean;
    /** Right of the section title: "Key 5". */
    caption?: string;
    title?: string;
    onchange: (f: (face: Face) => void) => void;
  } = $props();

  type Tab = 'label' | 'image' | 'widget';
  const tabOf = (f: Face): Tab => (f.widget ? 'widget' : f.image ? 'image' : 'label');
  let tab = $state<Tab>(untrack(() => tabOf(face)));
  // Follows the data when it changes under us (undo, another control), not on every keystroke.
  let lastKind = untrack(() => tabOf(face));
  $effect(() => {
    const k = tabOf(face);
    if (k !== lastKind) {
      lastKind = k;
      tab = k;
    }
  });

  const merged = $derived(span[0] * span[1] > 1);
  /** The merged picture as the user sees it: a keypad on its side swaps columns and rows. */
  const seen = $derived<[number, number]>(liveTurn % 180 === 90 ? [span[1], span[0]] : span);
  const px = $derived(round ? '240×240' : `${72 * seen[0]}×${72 * seen[1]}`);
  // Side by side while two fit, then one above the other.
  const wide = $derived(seen[0] > 2);
  const unit = $derived(round ? 92 : Math.floor(Math.min(72, (wide ? 280 : 128) / seen[0])));
  const tiles = $derived(Array.isArray(live) ? live : [live]);
  const isLive = $derived(tiles.some(Boolean));
  const WINDOWS = navigator.userAgent.includes('Windows');
  const fit = $derived(hasCapability('face_fit'));
  const sessionSources = $derived(hasCapability('session_sources_v1'));
  const refresh = $derived(hasCapability('widget_refresh'));

  let preview = $state('');
  $effect(() => {
    const snapshot = $state.snapshot(face);
    const args = merged ? { face: snapshot, span: [...seen] } : { face: snapshot };
    let stale = false;
    invoke<string>('preview_face', args).then((src) => !stale && (preview = src)).catch(() => !stale && (preview = ''));
    return () => (stale = true);
  });

  async function chooseImage() {
    const path = await pickImage();
    if (path) onchange((f) => (f.image = path));
  }

  function setTab(t: Tab) {
    tab = t;
    if (t !== 'widget' && face.widget) onchange((f) => (f.widget = undefined));
  }
  function pickWidget(kind: Widget['kind']) {
    if (kind === 'agent_session' && face.widget?.kind === kind) return;
    onchange((f) => {
      if (kind === 'agent_session') {
        f.widget = { kind };
        return;
      }
      const refresh = f.widget?.refresh ? { refresh: f.widget.refresh } : {};
      f.widget = kind === 'obs' ? { kind, show: 'scene', ...refresh } : kind === 'homeassistant' ? { kind, entity: '', ...refresh } : { kind, ...refresh };
    });
  }

  // Widgets the service lacks are hidden, unless this face already uses one.
  const widgets = $derived(WIDGETS.filter((w) => !w.cap || hasCapability(w.cap) || face.widget?.kind === w.kind));

  // OBS widgets: scene and input names from the running OBS.
  let obs = $state<ObsInfo | undefined>();
  $effect(() => {
    if (face.widget?.kind === 'obs' && !obs) invoke<ObsInfo>('obs_info').then((i) => (obs = i)).catch(() => {});
  });
  const setTimer = (name: string | undefined, duration: number | undefined) => onchange((f) => (f.widget = { ...f.widget!, kind: 'timer', name, duration: duration || undefined } as Widget));
  // Home Assistant widgets: entities from the connected Home Assistant.
  let ha = $state<HaInfo | undefined>();
  $effect(() => {
    if (face.widget?.kind === 'homeassistant' && !ha) invoke<HaInfo>('homeassistant_info').then((i) => (ha = i)).catch(() => {});
  });
  const setHa = (entity: string) => onchange((f) => (f.widget = { ...f.widget!, kind: 'homeassistant', entity } as Widget));
  const setObs = (show: ObsShow, name?: string) => onchange((f) => (f.widget = { ...f.widget!, kind: 'obs', show, name: name || undefined } as Widget));
</script>

<InspectorSection {title}>
  {#snippet action()}{#if caption}<span class="t-small muted">{caption}</span>{/if}{/snippet}

  <div class="previews" class:wide>
    <figure class="card design">
      <KeyFace src={preview} dial={round} size={unit} span={seen} />
      <figcaption>Design</figcaption>
    </figure>
    <figure class="card">
      {#if merged}
        <span class="turned" style="width:{seen[0] * unit}px;height:{seen[1] * unit}px">
          <span class="tiles" style="grid-template-columns:repeat({span[0]},{unit}px);transform:translate(-50%,-50%) rotate({liveTurn}deg)">
            {#each tiles as t, i (i)}<KeyFace src={t} size={unit - 2} />{/each}
          </span>
        </span>
      {:else}
        <span class="turn" style="transform: rotate({liveTurn}deg)"><KeyFace src={tiles[0]} dial={round} size={unit} /></span>
      {/if}
      <figcaption>{isLive ? `On device · ${px} live` : 'On device · not live'}</figcaption>
    </figure>
  </div>

  <fieldset class="body" disabled={readonly}>
    <Segmented
      full
      label="Face content"
      value={tab}
      onchange={setTab}
      options={[{ value: 'label', label: 'Icon & label' }, { value: 'image', label: 'Image' }, { value: 'widget', label: 'Widget' }]}
    />

    {#if tab === 'label'}
      <TextField label="Label" value={face.label ?? ''} placeholder="No label" oninput={(e) => { const v = e.currentTarget.value; onchange((f) => (f.label = v || undefined)); }} />
      {#if hasCapability('icons') || face.icon}
        <Field label="Icon" id={null}><IconPicker value={face.icon} onchange={(v) => onchange((f) => (f.icon = v))} /></Field>
      {/if}
      <div class="two">
        <Field label="Background" id={null}><ColorField value={face.background} onchange={(v) => onchange((f) => (f.background = v))} /></Field>
        <Field label="Text" id={null}><ColorField value={face.text_color} fallback="#ffffff" swatches={FACE_TEXT} onchange={(v) => onchange((f) => (f.text_color = v))} /></Field>
      </div>
      {#if round}<Hint>Round 240×240. Corners are cut, keep text in the middle 170 px.</Hint>{/if}
      {#if face.image}<Hint>An image is set: it shows behind the label{face.icon ? ' and hides the icon' : ''} (Image tab).</Hint>{/if}
    {:else if tab === 'image'}
      {#if face.image}
        <div class="file">
          <ImagePlus size={15} />
          <span class="t-body name" title={face.image}>{face.image.split(/[\\/]/).pop()}</span>
          <Button size="sm" variant="ghost" onclick={chooseImage}>Replace</Button>
          <IconButton icon={X} size="sm" label="Remove image" onclick={() => onchange((f) => (f.image = undefined))} />
        </div>
      {:else}
        <button type="button" class="drop" onclick={chooseImage}>
          <ImagePlus size={20} />
          <span class="t-body">Choose a PNG, JPEG or GIF</span>
          <span class="t-small muted">Cropped to {px} · GIFs play on the {round ? 'dial' : 'key'}</span>
        </button>
      {/if}
      <Field label="Fit" id={null}>
        <Segmented
          full
          label="Image fit"
          value={face.fit ?? 'fit'}
          disabled={!fit}
          onchange={(v) => onchange((f) => (f.fit = v === 'fit' ? undefined : v))}
          options={[{ value: 'fill', label: 'Fill' }, { value: 'fit', label: 'Fit' }, { value: 'center', label: 'Center' }]}
        />
      </Field>
      <ToggleRow label="Draw the label over the image" checked={!!face.label_over_image} disabled={!fit} title={fit ? undefined : 'Needs a newer service'} onchange={(v) => onchange((f) => (f.label_over_image = v || undefined))} />
      {#if !fit}<Hint warn>Fit and label over image need a newer service.</Hint>{/if}
    {:else}
      <div class="widgets" role="radiogroup" aria-label="Widget">
        {#each widgets as w (w.kind)}
          <button type="button" class="widget" disabled={w.kind === 'agent_session' && !sessionSources} class:on={face.widget?.kind === w.kind} role="radio" aria-checked={face.widget?.kind === w.kind} onclick={() => pickWidget(w.kind)}>
            <w.icon size={16} />
            <span class="t-chip">{w.label}</span>
            {#if w.lhm && WINDOWS}<span class="lhm">LHM</span>{/if}
          </button>
        {/each}
      </div>
      {#if face.widget}
        {@const w = face.widget}
        {#if WINDOWS && (w.kind === 'cpu_temp' || w.kind === 'gpu_temp' || w.kind === 'gpu_usage')}
          <Hint>{w.kind === 'cpu_temp' ? 'For CPU temperature' : 'For GPUs without NVIDIA monitoring'}, run LibreHardwareMonitor. If WMI readings are missing, enable Options › Remote Web Server on 127.0.0.1, port 8085.</Hint>
        {/if}
        {#if w.kind === 'clock'}
          <TextField label="Format" mono size="sm" value={w.format ?? ''} placeholder="%H:%M" onchange={(e) => { const v = e.currentTarget.value.trim(); onchange((f) => (f.widget = { ...f.widget!, kind: 'clock', format: v || undefined } as Widget)); }} />
        {:else if w.kind === 'agent_session'}
          {#if sessionSources}
            <AgentSessionEditor widget={w} control={face} {round} onchange={(widget) => onchange((f) => (f.widget = widget))} />
          {:else}
            <Hint warn>Agent sessions need a newer service.</Hint>
          {/if}
        {:else if w.kind === 'claude_session'}
          <Select label="Session" size="sm" value={w.slot ?? 0} onchange={(n) => onchange((f) => (f.widget = { ...f.widget!, kind: 'claude_session', slot: n } as Widget))} options={Array.from({ length: 15 }, (_, n) => ({ value: n, label: `Session ${n + 1}` }))} />
          <Hint>Shows the Claude Code session in that slot (waiting for you first, or as set by the sort order): its name and status colour. Pair it with the Claude action to bring the session up.</Hint>
        {:else if w.kind === 'timer'}
          <TextField label="Timer name" size="sm" value={w.name ?? ''} placeholder="Unnamed" onchange={(e) => setTimer(e.currentTarget.value.trim() || undefined, w.duration)} />
          <div class="two">
            <Field label="Minutes" id={null}><NumberField value={Math.floor((w.duration ?? 0) / 60)} min={0} max={5999} onchange={(m) => setTimer(w.name, (m ?? 0) * 60 + ((w.duration ?? 0) % 60))} /></Field>
            <Field label="Seconds" id={null}><NumberField value={(w.duration ?? 0) % 60} min={0} max={59} onchange={(s) => setTimer(w.name, Math.floor((w.duration ?? 0) / 60) * 60 + (s ?? 0))} /></Field>
          </div>
          <Hint>{w.duration ? 'Counts down and turns red at zero.' : 'At 0:00 this is a stopwatch. Set a time for a countdown.'} Give the key or dial Timer actions to start and reset it.</Hint>
        {:else if w.kind === 'obs'}
          <Select label="Shows" size="sm" value={w.show} onchange={(s) => setObs(s, s === w.show ? w.name : undefined)} options={OBS_SHOWS.map((o) => ({ value: o.show, label: o.label }))} />
          {#if w.show === 'scene'}
            <span class="t-label">Tally scene</span>
            <NamePicker label="Tally scene" value={w.name ?? ''} suggestions={obs?.scenes ?? []} live={obs?.scene} placeholder="Any: show the live scene" onchange={(n) => setObs('scene', n)} />
            <Hint>{w.name ? 'Lights up while this scene is live, like a tally light.' : 'Shows the name of the live scene. Name a scene to light up only while it is live.'}</Hint>
          {:else if w.show === 'mute'}
            <span class="t-label">Audio input</span>
            <NamePicker label="Audio input" value={w.name ?? ''} suggestions={obs?.inputs ?? []} placeholder="Mic/Aux" onchange={(n) => setObs('mute', n)} />
            <Hint warn={!w.name}>{w.name ? 'Lights up while this input is muted.' : 'Name the audio input to watch.'}</Hint>
          {:else if w.show === 'record' || w.show === 'stream'}
            <Hint>Lights up with the elapsed time while {w.show === 'record' ? 'recording' : 'live'}.</Hint>
          {:else}
            <Hint>Lights up while the {w.show === 'replay' ? 'replay buffer' : 'virtual camera'} is on.</Hint>
          {/if}
          <ObsHint info={obs} />
        {:else if w.kind === 'homeassistant'}
          <span class="t-label">Entity</span>
          <EntityPicker value={w.entity} entities={ha?.entities ?? []} domains={['light', 'switch', 'sensor', 'binary_sensor', 'media_player', 'cover', 'lock', 'climate', 'fan', 'input_boolean']} placeholder="light.desk" onchange={setHa} />
          <Hint warn={!w.entity}>{w.entity ? 'Lights up while it is on (a light in its own colour); a sensor shows its value. The caption is its name unless the key has a label.' : 'Name the entity to show.'}</Hint>
          <HaHint info={ha} />
        {/if}
        <!-- OBS, Home Assistant and session widgets follow events, timers their own seconds. -->
        {#if w.kind !== 'obs' && w.kind !== 'timer' && w.kind !== 'homeassistant' && w.kind !== 'agent_session'}
        <div class="refresh">
          <span class="t-body">Refresh every</span>
          <Segmented
            label="Refresh interval"
            value={w.refresh ?? 2}
            disabled={!refresh}
            onchange={(n) => onchange((f) => (f.widget = { ...f.widget!, refresh: n } as Widget))}
            options={[{ value: 1, label: '1 s' }, { value: 2, label: '2 s' }, { value: 5, label: '5 s' }]}
          />
        </div>
        {#if !refresh}<Hint warn>A custom refresh interval needs a newer service.</Hint>{/if}
        {/if}
      {/if}
    {/if}
  </fieldset>
</InspectorSection>

<style>
  .previews {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .card {
    margin: 0;
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 8px;
    padding: 14px 8px 10px;
    background: var(--color-sunken);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-well);
  }
  .card.design {
    border-color: var(--color-accent);
  }
  figcaption {
    font-size: var(--type-chip-size);
    color: var(--color-text-2);
    text-align: center;
  }
  .previews.wide {
    grid-template-columns: 1fr;
  }
  .turned {
    position: relative;
  }
  .tiles {
    position: absolute;
    left: 50%;
    top: 50%;
    display: grid;
    gap: 2px;
  }
  .turn {
    display: inline-flex;
  }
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
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .file {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 10px;
    color: var(--color-text-2);
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
  }
  .file .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-1);
  }
  .drop {
    display: grid;
    justify-items: center;
    gap: 4px;
    padding: 16px 10px;
    color: var(--color-text-2);
    background: transparent;
    border: 1px dashed var(--color-border-2);
    border-radius: var(--radius-well);
    cursor: pointer;
  }
  .drop:hover {
    border-color: var(--color-accent);
    color: var(--color-text-1);
  }
  .widgets {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }
  .widget {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 4px;
    min-height: 56px;
    padding: 8px 4px;
    color: var(--color-text-2);
    background: var(--color-raised);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control);
    cursor: pointer;
  }
  .widget:hover {
    color: var(--color-text-1);
    border-color: var(--color-border-2);
  }
  .widget.on {
    color: var(--color-accent);
    border-color: var(--color-accent);
    background: var(--color-selection);
  }
  .lhm {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: var(--type-micro-size);
    color: var(--color-text-2);
  }
  .refresh {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
</style>
