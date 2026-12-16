<!-- Home Assistant actions: the operation, then its entity and fields. Entities are free text with
     suggestions from the connected Home Assistant (`homeassistant_info`). Incomplete ids make no action yet. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { invoke } from '../../lib/backend';
  import { HA_DOMAINS, HA_OPS, haComplete, haEntity, haInitial, haOp, parseData, type HaOp } from '../../lib/homeassistant';
  import type { Action, HaAction, HaInfo } from '../../lib/types';
  import NumberField from '../ui/NumberField.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import TextField from '../ui/TextField.svelte';
  import { buildLevel, levelMode, levelNumber, VOLUME, type LevelMode } from './actions';
  import EntityPicker from './EntityPicker.svelte';
  import HaHint from './HaHint.svelte';
  import Hint from './Hint.svelte';

  let {
    value,
    onchange,
    defaultLevel = '+10',
  }: {
    value: Action | undefined;
    onchange: (a: Action | undefined) => void;
    /** What a fresh brightness or volume action says: `+10` or `{value}` (faders). */
    defaultLevel?: string;
  } = $props();

  const ha = $derived(value && 'homeassistant' in value ? value.homeassistant : undefined);
  // Local, so an operation and an entity not complete yet stay shown.
  let draft = $state<HaAction>(untrack(() => ha ?? haInitial(defaultLevel === '{value}' ? 'brightness' : 'toggle', '', defaultLevel)));
  $effect(() => {
    if (ha) draft = ha;
  });
  const op = $derived(haOp(draft));

  let info = $state<HaInfo | undefined>();
  $effect(() => {
    invoke<HaInfo>('homeassistant_info').then((i) => (info = i)).catch(() => {});
  });
  const entities = $derived(info?.entities ?? []);

  /** Keep the draft; emit it once its ids are complete, else no action. */
  function emit(a: HaAction) {
    draft = a;
    onchange(haComplete(a) ? { homeassistant: a } : undefined);
  }

  const setOp = (o: HaOp) => emit(haInitial(o, haEntity(draft) ?? '', defaultLevel));

  const lvl = $derived('brightness' in draft ? draft.brightness : 'volume' in draft ? draft.volume : 'position' in draft ? draft.position : { entity: '', level: defaultLevel });
  const lmode = $derived(levelMode(lvl.level));
  function setLevel(entity: string, level: string) {
    if (!VOLUME.test(level)) return;
    emit('volume' in draft ? { volume: { entity, level } } : 'position' in draft ? { position: { entity, level } } : { brightness: { entity, level } });
  }
  const setLevelMode = (m: LevelMode) => setLevel(lvl.entity, buildLevel(m, levelNumber(lvl.level) || (m === 'set' ? 50 : 10)));

  const call = $derived('call' in draft ? draft.call : { service: '', entity: undefined, data: undefined });
  let dataText = $state(untrack(() => ('call' in draft && draft.call.data ? JSON.stringify(draft.call.data) : '')));
  let dataError = $state<string | undefined>();
  function setCall(service: string, entity: string | undefined, text: string) {
    const parsed = parseData(text);
    dataError = parsed.error;
    if (parsed.error) return;
    emit({ call: { service, ...(entity ? { entity } : {}), ...(parsed.data ? { data: parsed.data } : {}) } });
  }

  const simple = (o: HaOp): o is 'toggle' | 'turn_on' | 'turn_off' | 'stop' => o === 'toggle' || o === 'turn_on' || o === 'turn_off' || o === 'stop';
  const levelNames: Record<string, { what: string; placeholder: string }> = {
    brightness: { what: 'Light', placeholder: 'light.desk' },
    volume: { what: 'Media player', placeholder: 'media_player.living_room' },
    position: { what: 'Cover', placeholder: 'cover.office_blind' },
  };
</script>

<div class="ha">
  <Select label="Home Assistant action" value={op} onchange={setOp} options={HA_OPS.map((o) => ({ value: o.op, label: o.label }))} />

  {#if simple(op)}
    <span class="t-label">Entity</span>
    <EntityPicker value={haEntity(draft) ?? ''} {entities} domains={HA_DOMAINS[op]} onchange={(e) => emit({ [op]: e } as HaAction)} />
    {#if op === 'toggle'}<Hint>Uses <code>homeassistant.toggle</code>: lights, switches, fans, covers, input booleans, ...</Hint>
    {:else if op === 'turn_on'}<Hint>Turns a light or switch on, activates a scene or runs a script.</Hint>
    {:else if op === 'stop'}<Hint>Stops a moving cover where it is; good on a knob or dial press next to a position turn.</Hint>{/if}
  {:else if op === 'brightness' || op === 'volume' || op === 'position'}
    <Segmented
      full
      label="What changes"
      value={lmode}
      onchange={setLevelMode}
      options={[{ value: 'up', label: op === 'position' ? 'Open' : 'Raise' }, { value: 'down', label: op === 'position' ? 'Close' : 'Lower' }, { value: 'set', label: 'Set to' }, { value: 'follow', label: 'Fader' }]}
    />
    {#if lmode !== 'follow'}
      <div class="inline">
        <span class="t-body">{lmode === 'set' ? 'Level' : 'Step per detent'}</span>
        <div class="num"><NumberField value={levelNumber(lvl.level)} min={0} max={100} unit="%" onchange={(v) => setLevel(lvl.entity, buildLevel(lmode, v ?? 0))} /></div>
      </div>
    {:else}
      <Hint>Follows the fader: <code>{'{value}'}</code> becomes its position, 0 to 100.</Hint>
    {/if}
    <span class="t-label">{levelNames[op].what}</span>
    <EntityPicker value={lvl.entity} {entities} domains={HA_DOMAINS[op]} placeholder={levelNames[op].placeholder} onchange={(e) => setLevel(e, lvl.level)} />
    {#if op === 'brightness'}<Hint>Lowering to 0% turns the light off; raising an off light turns it on.</Hint>
    {:else if op === 'position'}<Hint>100% is open, 0% closed. A fast turn keeps stepping from where the cover is heading, not where it has got to.</Hint>{/if}
  {:else}
    <TextField label="Service" mono size="sm" value={call.service} placeholder="media_player.media_next_track" onchange={(e) => setCall(e.currentTarget.value.trim(), call.entity, dataText)} />
    <span class="t-label">Target entity (optional)</span>
    <EntityPicker value={call.entity ?? ''} {entities} placeholder="None" onchange={(e) => setCall(call.service, e || undefined, dataText)} />
    <TextField
      label="Service data (JSON, optional)"
      mono
      size="sm"
      value={dataText}
      error={dataError}
      placeholder={'{"rgb_color": [255, 0, 0]}'}
      onchange={(e) => {
        dataText = e.currentTarget.value;
        setCall(call.service, call.entity, dataText);
      }}
    />
    <Hint>Any service from Developer tools → Actions in Home Assistant, as <code>domain.service</code>.</Hint>
  {/if}

  {#if !haComplete(draft) && !(op === 'call' && !call.service)}<Hint warn>Use an id like <code>light.desk</code>; the action is saved once it is complete.</Hint>{/if}
  <HaHint {info} />
</div>

<style>
  .ha {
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
