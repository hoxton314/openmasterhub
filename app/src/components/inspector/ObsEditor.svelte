<!-- OBS actions: the operation, then its fields. Scene and input names are free text with
     suggestions from the running OBS (`obs_info`). Empty names make no action yet. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { invoke } from '../../lib/backend';
  import { OBS_OPS, obsInitial, obsOp, obsState, type ObsOp } from '../../lib/obs';
  import type { Action, Mute, ObsAction, ObsInfo } from '../../lib/types';
  import NumberField from '../ui/NumberField.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import TextField from '../ui/TextField.svelte';
  import { buildLevel, levelMode, levelNumber, VOLUME, type LevelMode } from './actions';
  import Hint from './Hint.svelte';
  import NamePicker from './NamePicker.svelte';
  import ObsHint from './ObsHint.svelte';

  let {
    value,
    onchange,
    defaultVolume = '+2',
  }: {
    value: Action | undefined;
    onchange: (a: Action | undefined) => void;
    /** What a fresh volume action says: `+2` or `{value}` (faders). */
    defaultVolume?: string;
  } = $props();

  const obs = $derived(value && 'obs' in value ? value.obs : undefined);
  // Local, so an operation whose name is not typed yet stays chosen.
  let op = $state<ObsOp>(untrack(() => (obs ? obsOp(obs) : defaultVolume === '{value}' ? 'volume' : 'record')));
  $effect(() => {
    if (obs) op = obsOp(obs);
  });

  let info = $state<ObsInfo | undefined>();
  $effect(() => {
    invoke<ObsInfo>('obs_info').then((i) => (info = i)).catch(() => {});
  });
  const scenes = $derived(info?.scenes ?? []);
  const inputs = $derived(info?.inputs ?? []);

  /** Emit an action, or none while a required name is empty. */
  function emit(a: ObsAction) {
    const name = 'scene' in a ? a.scene : 'mute' in a ? a.mute.input : 'volume' in a ? a.volume.input : 'source' in a ? a.source.name : 'hotkey' in a ? a.hotkey : 'x';
    onchange(name.trim() ? { obs: a } : undefined);
  }

  function setOp(o: ObsOp) {
    op = o;
    // Names carry over between mute and volume.
    const input = obs && 'mute' in obs ? obs.mute.input : obs && 'volume' in obs ? obs.volume.input : undefined;
    emit(obsInitial(o, { input, scene: o === 'scene' ? (info?.scene ?? scenes[0]) : undefined }, defaultVolume));
  }

  const mute = $derived(obs && 'mute' in obs ? obs.mute : { input: '', state: undefined as Mute | undefined });
  const vol = $derived(obs && 'volume' in obs ? obs.volume : { input: '', level: defaultVolume });
  const src = $derived(obs && 'source' in obs ? obs.source : { name: '', scene: undefined as string | undefined, state: undefined as Mute | undefined });
  const lmode = $derived(levelMode(vol.level));

  function setLevel(level: string) {
    if (VOLUME.test(level)) emit({ volume: { input: vol.input, level } });
  }
  function setLevelMode(m: LevelMode) {
    const n = levelNumber(vol.level);
    setLevel(buildLevel(m, n || (m === 'set' ? 50 : 2)));
  }
  const setSource = (name: string, scene: string | undefined, state: Mute) =>
    emit({ source: { name, ...(scene ? { scene } : {}), ...obsState(state) } });

  const SWITCH = [{ value: 'toggle', label: 'Toggle' }, { value: 'start', label: 'Start' }, { value: 'stop', label: 'Stop' }] as const;
</script>

<div class="obs">
  <Select label="OBS action" value={op} onchange={setOp} options={OBS_OPS.map((o) => ({ value: o.op, label: o.label }))} />

  {#if op === 'scene'}
    <NamePicker label="Scene" value={obs && 'scene' in obs ? obs.scene : ''} suggestions={scenes} live={info?.scene} placeholder="Scene name" onchange={(s) => emit({ scene: s })} />
  {:else if op === 'scenes'}
    <Segmented full label="Direction" value={obs && 'scenes' in obs ? obs.scenes : 'next'} onchange={(d) => emit({ scenes: d })} options={[{ value: 'next', label: 'Next' }, { value: 'prev', label: 'Previous' }]} />
    <Hint>Steps through OBS's scene list and wraps around. Fits the dial, knobs and rollers.</Hint>
  {:else if op === 'record'}
    <Segmented full label="Recording" value={obs && 'record' in obs ? obs.record : 'toggle'} onchange={(r) => emit({ record: r })} options={[...SWITCH, { value: 'pause', label: 'Pause' }]} />
    {#if obs && 'record' in obs && obs.record === 'pause'}<Hint>Pauses a running recording, or resumes it.</Hint>{/if}
  {:else if op === 'stream'}
    <Segmented full label="Streaming" value={obs && 'stream' in obs ? obs.stream : 'toggle'} onchange={(s) => emit({ stream: s })} options={[...SWITCH]} />
  {:else if op === 'replay'}
    <Segmented full label="Replay buffer" value={obs && 'replay' in obs ? obs.replay : 'save'} onchange={(r) => emit({ replay: r })} options={[{ value: 'save', label: 'Save' }, ...SWITCH]} />
    <Hint>The replay buffer must be on in OBS (Settings → Output → Replay Buffer).</Hint>
  {:else if op === 'virtualcam'}
    <Segmented full label="Virtual camera" value={obs && 'virtualcam' in obs ? obs.virtualcam : 'toggle'} onchange={(v) => emit({ virtualcam: v })} options={[...SWITCH]} />
  {:else if op === 'mute'}
    <Segmented
      full
      label="Mute state"
      value={mute.state ?? 'toggle'}
      onchange={(s) => emit({ mute: { input: mute.input, ...obsState(s) } })}
      options={[{ value: 'toggle', label: 'Toggle' }, { value: 'on', label: 'Mute' }, { value: 'off', label: 'Unmute' }]}
    />
    <span class="t-label">Audio input</span>
    <NamePicker label="Audio input" value={mute.input} suggestions={inputs} placeholder="Mic/Aux" onchange={(i) => emit({ mute: { input: i, ...obsState(mute.state ?? 'toggle') } })} />
  {:else if op === 'volume'}
    <Segmented
      full
      label="What changes"
      value={lmode}
      onchange={setLevelMode}
      options={[{ value: 'up', label: 'Raise' }, { value: 'down', label: 'Lower' }, { value: 'set', label: 'Set to' }, { value: 'follow', label: 'Fader' }]}
    />
    {#if lmode !== 'follow'}
      <div class="inline">
        <span class="t-body">{lmode === 'set' ? 'Level' : 'Step per detent'}</span>
        <div class="num"><NumberField value={levelNumber(vol.level)} min={0} max={100} unit="%" onchange={(v) => setLevel(buildLevel(lmode, v ?? 0))} /></div>
      </div>
    {:else}
      <Hint>Follows the fader: <code>{'{value}'}</code> becomes its position, 0 to 100.</Hint>
    {/if}
    <span class="t-label">Audio input</span>
    <NamePicker label="Audio input" value={vol.input} suggestions={inputs} placeholder="Mic/Aux" onchange={(i) => emit({ volume: { input: i, level: vol.level } })} />
    <Hint>As OBS's mixer slider shows it.</Hint>
  {:else if op === 'source'}
    <Segmented
      full
      label="Visibility"
      value={src.state ?? 'toggle'}
      onchange={(s) => setSource(src.name, src.scene, s)}
      options={[{ value: 'toggle', label: 'Toggle' }, { value: 'on', label: 'Show' }, { value: 'off', label: 'Hide' }]}
    />
    <span class="t-label">Source</span>
    <NamePicker label="Source" value={src.name} suggestions={inputs} placeholder="Webcam" onchange={(n) => setSource(n, src.scene, src.state ?? 'toggle')} />
    <span class="t-label">In scene</span>
    <NamePicker label="In scene" value={src.scene ?? ''} suggestions={scenes} live={info?.scene} placeholder="The program scene" onchange={(s) => setSource(src.name, s || undefined, src.state ?? 'toggle')} />
    <Hint>Leave the scene empty for whichever scene is live.</Hint>
  {:else}
    <TextField
      label="Hotkey"
      mono
      size="sm"
      value={obs && 'hotkey' in obs ? obs.hotkey : ''}
      placeholder="OBSBasic.Screenshot"
      onchange={(e) => emit({ hotkey: e.currentTarget.value.trim() })}
    />
    <Hint>OBS's internal hotkey name, e.g. <code>OBSBasic.Screenshot</code> or <code>OBSBasic.StartRecording</code>.</Hint>
  {/if}

  <ObsHint {info} />
</div>

<style>
  .obs {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    gap: 10px;
  }
  .inline {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .num {
    width: 110px;
  }
</style>
