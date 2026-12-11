<!-- A connected module: identity, rotation, identify, its own controls, and the base's placement and lights. -->
<script lang="ts">
  import { ArrowLeft, ArrowRight, Copy, Undo2, Zap } from 'lucide-svelte';
  import { invoke } from '../../lib/backend';
  import { currentProfile, edit, editor, hasCapability, hub, moduleLeds, toast } from '../../lib/hub.svelte';
  import { ownLights, shareLights } from '../../lib/moduleLeds';
  import { baseChain, laneOf } from '../../lib/model';
  import { backlightOf, withBacklight } from '../../lib/leds';
  import { orderBases } from '../../lib/baseOrder';
  import { orientationOf, setOrientation } from '../../lib/orientation';
  import { ui } from '../../lib/ui.svelte';
  import type { Config, ControlSet, LedModule, ModuleConfig, ModuleState, Orientation, Screen } from '../../lib/types';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import Field from '../ui/Field.svelte';
  import InspectorSection from '../ui/InspectorSection.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import Select from '../ui/Select.svelte';
  import Slider from '../ui/Slider.svelte';
  import TextField from '../ui/TextField.svelte';
  import Hint from './Hint.svelte';
  import LedBrightness from './LedBrightness.svelte';
  import LedColor from './LedColor.svelte';
  import LedRules from './LedRules.svelte';
  import ToggleRow from './ToggleRow.svelte';

  let { module }: { module: ModuleState } = $props();

  const ORIENTATIONS: { value: Orientation; label: string }[] = [
    { value: 'auto', label: 'Automatic' },
    { value: 'landscape', label: 'Landscape' },
    { value: 'portrait', label: 'Portrait' },
    { value: 'landscape_flipped', label: 'Landscape, upside down' },
    { value: 'portrait_flipped', label: 'Portrait, upside down' },
  ];
  const mask = (s: string) => `•••• ${s.slice(-4)}`;
  const pl = $derived(module.placement);
  const span = (from: number, n: number) => (n > 1 ? `${from + 1}–${from + n}` : `${from + 1}`);
  const position = $derived(pl ? `Columns ${span(pl.col, pl.cols)}, rows ${span(pl.row, pl.rows)}` : 'unknown');
  const orientation = $derived(orientationOf(hub.config, module.serial));
  // This Base's own rotation (90 or 270: lying landscape); older services report only the main Base's.
  const tilt = $derived((module.rotation ?? hub.state.rotation ?? 90) % 180 === 90 ? 'landscape' : 'portrait');
  const hasLeds = $derived(module.kind === 'base' || module.kind === 'fader' || module.kind === 'knob');
  const perModule = $derived(hasCapability('module_brightness'));
  // The keypad and dial each have their own backlight; the Base sets both.
  const screen = $derived<Screen | undefined>(perModule && (module.kind === 'keypad' || module.kind === 'dial') ? module.kind : undefined);
  const screenLevel = $derived(backlightOf(hub.config.backlight, screen ?? 'keypad'));
  const mixedScreens = $derived(!screen && backlightOf(hub.config.backlight, 'keypad') !== backlightOf(hub.config.backlight, 'dial'));

  function setScreen(v: number) {
    edit((c) => {
      c.backlight = screen ? withBacklight(c.backlight, screen, v) : v;
    }, { label: 'change screen brightness', coalesce: `screen-b:${screen ?? 'all'}` });
  }
  const hasScreen = $derived(module.kind === 'base' || module.kind === 'keypad' || module.kind === 'dial');

  // ─── own controls ([[profile.module]]) ───
  const profile = $derived(currentProfile());
  const lane = $derived(profile && module.kind !== 'base' ? laneOf(hub.config, profile.name, module.serial, module.kind) : undefined);
  const WHAT: Record<string, string> = { keypad: 'pages', dial: 'dial', knob: 'knobs', fader: 'faders', roller: 'rollers' };
  const what = $derived(WHAT[module.kind] ?? 'controls');
  const clone = <T,>(x: T): T => JSON.parse(JSON.stringify(x));

  /** What the module shows now (the profile's, else a base's), as a start for its own. */
  function seed(c: Config, name: string): ControlSet {
    const chain = [c.profile?.find((p) => p.name === name), ...baseChain(c, name)];
    const from = (pick: (p: ControlSet) => unknown) => chain.find((p) => p && pick(p));
    switch (module.kind) {
      case 'keypad': {
        const p = from((p) => p.page?.length);
        return { page: clone(p?.page ?? [{ name: 'Main', key: [] }]), folder: clone(p?.folder ?? []) };
      }
      case 'dial': return { dial: clone(from((p) => p.dial)?.dial ?? {}) };
      case 'knob': return { knob: clone(from((p) => p.knob?.length)?.knob ?? [{ index: 0 }]) };
      case 'fader': return { fader: clone(from((p) => p.fader?.length)?.fader ?? [{ index: 0 }]) };
      case 'roller': return { roller: clone(from((p) => p.roller?.length)?.roller ?? [{ side: 'left' }]) };
      default: return {};
    }
  }

  /** Give this module its own controls in the edited profile, starting from what it shows. */
  function ownControls() {
    const name = profile?.name;
    if (!name) return;
    edit((c) => {
      const p = c.profile?.find((x) => x.name === name);
      if (!p) return;
      p.module ??= [];
      let m: ModuleConfig | undefined = p.module.find((x) => x.serial === module.serial);
      if (!m) p.module.push((m = { serial: module.serial }));
      Object.assign(m, seed(c, name));
    }, { label: `own ${what} for a ${module.kind}` });
    editor.module = module.serial;
  }

  /** Back to the profile's controls: drop what this module's section sets for its kind. */
  function shareControls() {
    const name = profile?.name;
    edit((c) => {
      const m = c.profile?.find((x) => x.name === name)?.module?.find((x) => x.serial === module.serial);
      if (!m) return;
      if (module.kind === 'keypad') (delete m.page, delete m.folder);
      else if (module.kind === 'dial') delete m.dial;
      else delete m[module.kind as 'knob' | 'fader' | 'roller'];
    }, { label: `shared ${what} for a ${module.kind}` });
  }

  function rename(v: string) {
    const name = profile?.name;
    edit((c) => {
      const m = c.profile?.find((x) => x.name === name)?.module?.find((x) => x.serial === module.serial);
      if (m) m.name = v.trim() || undefined;
    }, { label: 'rename module', coalesce: `module-name:${module.serial}` });
  }

  // ─── own lights (`leds` in [[profile.module]]) ───
  const ownLeds = $derived(hasLeds ? moduleLeds(module.serial) : undefined);
  const twins = $derived(hub.modules.filter((m) => m.kind === module.kind).length);
  const ledKind = $derived(module.kind as LedModule);

  // ─── where this Base sits among several on the canvas ───
  const bases = $derived(module.kind === 'base' ? orderBases(hub.modules, ui.baseOrder) : []);
  // With several Bases (and a service that pins them one by one) the orientation is this Base's own.
  const ownOrientation = $derived(bases.length > 1 && hasCapability('base_orientation'));
  const at = $derived(bases.indexOf(module.serial));
  function moveBase(by: -1 | 1) {
    const order = [...bases];
    const to = at + by;
    if (at < 0 || to < 0 || to >= order.length) return;
    [order[at], order[to]] = [order[to], order[at]];
    ui.setBaseOrder(order);
  }

  async function identify() {
    try {
      await invoke('identify', { serial: module.serial });
      toast({ text: 'Flashing the module for 3 seconds', timeout: 3000 });
    } catch (e) {
      toast({ text: `Could not identify: ${e}`, kind: 'warning' });
    }
  }
</script>

{#if module.needs_replug}
  <div class="pad">
    <Banner kind="warning">
      <strong class="t-body">Replug this module</strong>
      <p class="t-small muted">It ignores the service until it is unplugged and plugged in again. Use the app's hardware page for the steps.</p>
    </Banner>
  </div>
{/if}

{#if module.firmware_update}
  <div class="pad">
    <Banner kind="warning">
      <strong class="t-body">Update this module's firmware</strong>
      <p class="t-small muted">Firmware {module.firmware} is older than {module.firmware_update}, so images may show as a garbled band. Update it with Cooler Master's MasterHUB app while the service is stopped, then replug the hub.</p>
    </Banner>
  </div>
{/if}

<InspectorSection title="Module">
  <dl class="facts">
    <dt>Serial</dt><dd class="t-mono">{mask(module.serial)}</dd>
    <dt>Firmware</dt><dd class="t-mono">{module.firmware ?? 'unknown'}</dd>
    {#if module.socket}<dt>Socket</dt><dd class="t-mono">{module.socket}</dd>{/if}
    <dt>Position</dt><dd>{position}</dd>
    {#if pl}<dt>Rotation</dt><dd>{pl.rotation}°</dd>{/if}
  </dl>
  {#if pl}<Hint>Detected from the Base. Rotation is not editable yet.</Hint>{/if}
</InspectorSection>

{#if hasCapability('identify')}
  <InspectorSection title="Identify">
    <Hint>Flashes this module's lights white for 3 seconds so you can find it on the desk.</Hint>
    <div class="row"><Button size="sm" icon={Zap} onclick={identify}>Flash this module</Button></div>
  </InspectorSection>
{/if}

{#if hasCapability('module_controls') && module.kind !== 'base' && profile}
  <InspectorSection title="Controls">
    {#if lane && lane.profile !== profile.name}
      <Hint>This {module.kind} has {what} of its own, set in {lane.profile} (base profile).</Hint>
      <div class="row"><Button size="sm" icon={Copy} onclick={ownControls}>Copy them into {profile.name}</Button></div>
    {:else if lane}
      <Hint>This {module.kind} has {what} of its own in {profile.name}; select its controls to edit them. Other {module.kind}s show the profile's.</Hint>
      <TextField label="Name" size="sm" value={lane.module.name ?? ''} placeholder="Left {module.kind}" oninput={(e) => rename(e.currentTarget.value)} />
      <div class="row"><Button size="sm" icon={Undo2} onclick={shareControls}>Use the profile's {what}</Button></div>
    {:else}
      <Hint>Shows the {what} of {profile.name}, like every {module.kind} without its own.</Hint>
      <div class="row"><Button size="sm" icon={Copy} onclick={ownControls}>Give it its own {what}</Button></div>
    {/if}
  </InspectorSection>
{/if}

{#if module.kind === 'base'}
  <InspectorSection title="Base">
    <Select label="Orientation" value={orientation} options={ORIENTATIONS} onchange={(v) => edit((c) => setOrientation(c, v, ownOrientation ? module.serial : undefined, module.serial), { label: 'change orientation' })} />
    {#if ownOrientation}<Hint>This Base only; the default for every Base is in Global.</Hint>{/if}
    {#if orientation === 'auto'}<Hint>Auto uses the tilt sensor. Now: {tilt}.</Hint>{/if}
    <ToggleRow label="Upright screens" checked={hub.config.upright !== false} onchange={(on) => edit((c) => (c.upright = on ? undefined : false), { label: 'change upright screens' })} />
    <Hint>Turns key and dial images to read upright from your side.</Hint>
    {#if bases.length > 1}
      <Field label="Place on the canvas" id="base-order" help="Base {at + 1} of {bases.length} from the left. Only changes the drawing, to match your desk.">
        <div class="row gap">
          <Button size="sm" icon={ArrowLeft} disabled={at <= 0} onclick={() => moveBase(-1)}>Move left</Button>
          <Button size="sm" icon={ArrowRight} disabled={at >= bases.length - 1} onclick={() => moveBase(1)}>Move right</Button>
        </div>
      </Field>
    {/if}
  </InspectorSection>
  <InspectorSection title="Base light">
    <LedColor kind="base" serial={module.serial} />
    <LedRules zone="base" serial={module.serial} />
  </InspectorSection>
{/if}

{#if hasLeds}
  <InspectorSection title="Lights">
    {#if hasCapability('module_leds') && profile && (twins > 1 || ownLeds)}
      {#if ownLeds && ownLeds.profile !== profile.name}
        <Hint>This {module.kind} has lights of its own, set in {ownLeds.profile} (base profile).</Hint>
        <div class="row"><Button size="sm" icon={Copy} onclick={() => ownLights(module.serial, ledKind)}>Copy them into {profile.name}</Button></div>
      {:else if ownLeds}
        <Hint>This {module.kind} has lights of its own in {profile.name}. Other {module.kind}s show the profile's.</Hint>
        <div class="row"><Button size="sm" icon={Undo2} onclick={() => shareLights(module.serial, ledKind)}>Use the profile's lights</Button></div>
      {:else}
        <Hint>Same lights as every other {module.kind}.</Hint>
        <div class="row"><Button size="sm" icon={Copy} onclick={() => ownLights(module.serial, ledKind)}>Give it its own lights</Button></div>
      {/if}
    {/if}
    <LedBrightness kind={ledKind} serial={module.serial} />
  </InspectorSection>
{/if}
{#if hasScreen}
  <InspectorSection title="Screens" divider={false}>
    <Field label="Screen brightness" id="screen-b" help={screen ? `${screenLevel}%. This ${screen} only.` : mixedScreens ? 'Keypad and dial differ; moving the slider sets both.' : `${screenLevel}%. Keypad and dial.`}>
      <Slider id="screen-b" value={screenLevel} onchange={setScreen} />
    </Field>
  </InspectorSection>
{/if}

<style>
  .pad {
    padding: 14px var(--size-panel-pad) 0;
  }
  .facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 16px;
    margin: 0;
  }
  dt {
    color: var(--color-text-2);
  }
  dd {
    margin: 0;
    min-width: 0;
    text-align: right;
    color: var(--color-text-1);
    user-select: text;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row {
    display: flex;
  }
  .gap {
    gap: 8px;
  }
</style>
