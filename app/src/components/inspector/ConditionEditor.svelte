<!-- A `when` condition: while audio is muted, while OBS is in a state, or while a command succeeds. -->
<script lang="ts">
  import { invoke } from '../../lib/backend';
  import { conditionKind, mutedMode, type ConditionKind, type MutedMode } from '../../lib/conditions';
  import { hub } from '../../lib/hub.svelte';
  import { OBS_SHOWS } from '../../lib/obs';
  import type { AudioInfo, AudioTarget, Condition, ObsInfo, ObsShow } from '../../lib/types';
  import Select from '../ui/Select.svelte';
  import TextField from '../ui/TextField.svelte';
  import Hint from './Hint.svelte';
  import NamePicker from './NamePicker.svelte';
  import ObsHint from './ObsHint.svelte';

  let {
    value,
    onchange,
    suggestion,
    none = 'Never',
  }: {
    value: Condition | undefined;
    onchange: (c: Condition | undefined) => void;
    /** Offered first when a kind is picked (the key's own mute target, say). */
    suggestion?: Condition;
    /** Label of the "no condition" choice. */
    none?: string;
  } = $props();

  const kind = $derived(value ? conditionKind(value) : 'none');
  const WINDOWS = navigator.userAgent.includes('Windows');

  function setKind(k: ConditionKind | 'none') {
    if (k === kind) return;
    if (k === 'none') return onchange(undefined);
    if (suggestion && conditionKind(suggestion) === k) return onchange(structuredClone(suggestion));
    onchange(k === 'muted' ? { muted: { input: 'default' } } : k === 'obs' ? { obs: { show: 'record' } } : { command: '' });
  }

  // Muted
  const target = $derived<AudioTarget>(value && 'muted' in value ? value.muted : {});
  const mode = $derived(mutedMode(target));
  const groups = $derived(hub.config.audio_group ?? []);
  let audio = $state<AudioInfo>({ apps: [], outputs: [], inputs: [] });
  $effect(() => {
    if (kind === 'muted') invoke<AudioInfo>('audio_info').then((a) => (audio = a)).catch(() => {});
  });
  const MODES: { value: MutedMode; label: string }[] = [
    { value: 'input', label: 'Default microphone' },
    { value: 'output', label: 'Default output' },
    { value: 'input_device', label: 'A microphone' },
    { value: 'output_device', label: 'An output device' },
    { value: 'app', label: 'One app' },
    { value: 'group', label: 'Audio group' },
  ];
  function setMode(m: MutedMode) {
    const t: AudioTarget =
      m === 'output' ? {}
      : m === 'input' ? { input: 'default' }
      : m === 'input_device' ? { input: audio.inputs[0] ?? '' }
      : m === 'output_device' ? { output: audio.outputs[0] ?? '' }
      : m === 'app' ? { app: audio.apps[0] ?? '' }
      : { group: groups[0].name };
    onchange({ muted: t });
  }
  const name = $derived(target.input ?? target.output ?? target.app ?? '');
  const setName = (n: string) => {
    const key = mode === 'app' ? 'app' : mode === 'input_device' ? 'input' : 'output';
    onchange({ muted: { [key]: n } });
  };
  const names = $derived(mode === 'app' ? audio.apps : mode === 'input_device' ? audio.inputs : audio.outputs);

  // OBS
  const obsCond = $derived(value && 'obs' in value ? value.obs : undefined);
  let obs = $state<ObsInfo | undefined>();
  $effect(() => {
    if (kind === 'obs' && !obs) invoke<ObsInfo>('obs_info').then((i) => (obs = i)).catch(() => {});
  });
  const setObs = (show: ObsShow, n?: string) => onchange({ obs: { show, ...(n ? { name: n } : {}) } });
  const OBS_LABELS: Record<ObsShow, string> = {
    scene: 'A scene is live',
    record: 'Recording',
    stream: 'Streaming',
    replay: 'Replay buffer on',
    virtualcam: 'Virtual camera on',
    mute: 'An input is muted',
  };

  const command = $derived(value && 'command' in value ? value.command : '');
</script>

<div class="cond">
  <Select
    label="Changes when"
    size="sm"
    value={kind}
    onchange={setKind}
    options={[
      { value: 'none', label: none },
      { value: 'muted', label: 'Audio is muted' },
      { value: 'obs', label: 'OBS is in a state' },
      { value: 'command', label: 'A command succeeds' },
    ]}
  />

  {#if kind === 'muted'}
    <Select label="Muted" size="sm" value={mode} onchange={setMode} options={MODES.map((m) => ({ ...m, disabled: m.value === 'group' && !groups.length }))} />
    {#if mode === 'group'}
      <Select label="Group" size="sm" value={target.group ?? ''} onchange={(g) => onchange({ muted: { group: g } })} options={groups.map((g) => ({ value: g.name, label: g.name }))} />
    {:else if mode !== 'input' && mode !== 'output'}
      <NamePicker label={mode === 'app' ? 'App' : 'Device'} value={name} suggestions={names} placeholder={mode === 'app' ? (WINDOWS ? 'Discord.exe' : 'discord') : 'Device name'} onchange={setName} />
      <Hint>{mode === 'app' ? 'Muted when every stream of the app is muted; * is a wildcard.' : 'Device name as your system shows it; * is a wildcard.'}</Hint>
    {/if}
  {:else if kind === 'obs' && obsCond}
    <Select label="While" size="sm" value={obsCond.show} onchange={(s) => setObs(s, s === obsCond.show ? obsCond.name : undefined)} options={OBS_SHOWS.map((o) => ({ value: o.show, label: OBS_LABELS[o.show] }))} />
    {#if obsCond.show === 'scene'}
      <NamePicker label="Scene" value={obsCond.name ?? ''} suggestions={obs?.scenes ?? []} live={obs?.scene} placeholder="Scene name" onchange={(n) => setObs('scene', n)} />
    {:else if obsCond.show === 'mute'}
      <NamePicker label="Audio input" value={obsCond.name ?? ''} suggestions={obs?.inputs ?? []} placeholder="Mic/Aux" onchange={(n) => setObs('mute', n)} />
      {#if !obsCond.name}<Hint warn>Name the audio input to watch.</Hint>{/if}
    {/if}
    <ObsHint info={obs} />
  {:else if kind === 'command'}
    <TextField
      label="Command"
      mono
      size="sm"
      value={command}
      placeholder={WINDOWS ? 'tasklist | find "obs64.exe"' : 'pgrep -x obs'}
      onchange={(e) => onchange({ command: e.currentTarget.value })}
    />
    <Hint warn={!command.trim()}>Runs every 2 seconds; on while it exits with 0. Keep it quick (3 s at most).</Hint>
  {/if}
</div>

<style>
  .cond {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    min-width: 0;
  }
</style>
