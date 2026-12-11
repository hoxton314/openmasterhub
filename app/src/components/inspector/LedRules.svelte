<!-- LED changes for one LED (the Base light, a knob ring, a fader track): another colour or
     effect while a condition holds. Writes to the module's own lights, else to the profile's own
     LED override when it has one, else to the global LEDs, like LedColor. -->
<script lang="ts">
  import { Plus, X } from 'lucide-svelte';
  import { rulesFor, sameZone, zoneLabel, zonesOf } from '../../lib/conditions';
  import { currentProfile, edit, editor, hasCapability, hub, moduleLeds, moduleLedsMut } from '../../lib/hub.svelte';
  import { LED_COLORS } from '../../lib/palette';
  import type { Condition, LedEffect, LedRule, LedZone, Leds } from '../../lib/types';
  import Button from '../ui/Button.svelte';
  import ColorField from '../ui/ColorField.svelte';
  import IconButton from '../ui/IconButton.svelte';
  import Select from '../ui/Select.svelte';
  import ConditionEditor from './ConditionEditor.svelte';
  import Hint from './Hint.svelte';

  let { zone, serial: module }: { zone: LedZone; serial?: string } = $props();

  const supported = $derived(hasCapability('conditions'));
  const profile = $derived(currentProfile());
  const serial = $derived(module ?? editor.module);
  // A module's own list replaces the profile's, so it is edited only once it has one.
  const mod = $derived(moduleLeds(serial));
  const modRules = $derived(!!mod?.leds.rule);
  const own = $derived(!!profile?.leds);
  const leds = $derived(modRules ? mod?.leds : own ? profile?.leds : hub.config.leds);
  const rules = $derived(rulesFor(leds, zone));

  const EFFECTS: { value: LedEffect; label: string }[] = [
    { value: 'static', label: 'Steady' },
    { value: 'breathing', label: 'Breathing' },
    { value: 'strobe', label: 'Strobe' },
    { value: 'cycling', label: 'Colour cycle' },
    { value: 'rainbow', label: 'Rainbow' },
    { value: 'off', label: 'Off' },
  ];

  function change(f: (rules: LedRule[]) => void, label: string, coalesce?: string) {
    const name = profile?.name;
    const s = mod ? serial : undefined;
    edit((c) => {
      const target: Leds | undefined = s ? moduleLedsMut(c, s) : own ? c.profile?.find((p) => p.name === name)?.leds : (c.leds ??= {});
      if (!target) return;
      // Not `(target.rule ??= [])`: that is the raw array, not the state proxy.
      // Lights of a module's own without a list start from the profile's changes.
      target.rule ??= s ? (JSON.parse(JSON.stringify(leds?.rule ?? [])) as LedRule[]) : [];
      const list = target.rule;
      f(list);
      // An empty list of a module's own still keeps the profile's changes off it.
      if (!list.length && !s) target.rule = undefined;
    }, { label, coalesce });
  }
  // A fresh rule watches the default microphone.
  const fresh = (): LedRule => ({ when: { muted: { input: 'default' } }, led: zone, color: '#ff0000' });
  const set = (i: number, f: (r: LedRule) => void, coalesce?: string) => change((l) => l[i] && f(l[i]), 'change LED change', coalesce);
  const setWhen = (i: number, c: Condition | undefined) => (c ? set(i, (r) => (r.when = c)) : remove(i));
  // Removing it for this LED only: a rule shared with other LEDs keeps them.
  function remove(i: number) {
    change((l) => {
      const rest = zonesOf(l[i]).filter((z) => !sameZone(z, zone));
      if (rest.length) l[i].led = rest.length === 1 ? rest[0] : rest;
      else l.splice(i, 1);
    }, 'remove LED change');
  }
  const others = (r: LedRule) => zonesOf(r).filter((z) => !sameZone(z, zone)).map(zoneLabel);
</script>

{#if supported || rules.length}
  <div class="rules">
    {#each rules as { rule, i } (i)}
      <div class="rule">
        <div class="head">
          <span class="t-label">Change {rules.length > 1 ? rules.findIndex((x) => x.i === i) + 1 : ''}</span>
          <IconButton icon={X} size="sm" label="Remove this change" onclick={() => remove(i)} />
        </div>
        <ConditionEditor value={rule.when} none="Remove" onchange={(c) => setWhen(i, c)} />
        <div class="two">
          <ColorField label="Colour" value={rule.color} swatches={LED_COLORS} onchange={(v) => set(i, (r) => (r.color = v), `ledrule:${i}:color`)} />
          <Select label="Effect" size="sm" value={rule.effect ?? 'static'} options={EFFECTS} onchange={(e) => set(i, (r) => (r.effect = e === 'static' ? undefined : e))} />
        </div>
        {#if others(rule).length}<Hint>Also changes {others(rule).join(', ')}.</Hint>{/if}
      </div>
    {/each}
    <div class="row">
      <Button size="sm" variant="ghost" icon={Plus} disabled={!supported} onclick={() => change((l) => l.push(fresh()), 'add LED change')}>Change it while…</Button>
    </div>
    {#if !supported}<Hint warn>LED changes need a newer service.</Hint>
    {:else if !rules.length}<Hint>Another colour or effect while a mic is muted, OBS records or a command succeeds.{mod ? ' For this module only.' : own ? ` For ${profile?.name} only.` : ''}</Hint>{/if}
  </div>
{/if}

<style>
  .rules {
    display: grid;
    gap: 10px;
    min-width: 0;
  }
  .rule {
    display: grid;
    gap: 10px;
    padding: 10px;
    background: var(--color-sunken);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-well);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .row {
    display: flex;
  }
</style>
