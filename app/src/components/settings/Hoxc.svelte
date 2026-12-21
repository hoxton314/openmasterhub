<!-- Settings › hox-commander: the hub's address and PIN, the keypad prompts and the Base light, and whether the service is connected. Saved to [hoxc]. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCw } from 'lucide-svelte';
  import { invoke } from '../../lib/backend';
  import { edit, hasCapability, hub } from '../../lib/hub.svelte';
  import type { HoxcInfo, HoxcSettings } from '../../lib/types';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import StatusDot from '../ui/StatusDot.svelte';
  import TextField from '../ui/TextField.svelte';
  import Toggle from '../ui/Toggle.svelte';
  import Page from './Page.svelte';
  import Row from './Row.svelte';

  const supported = $derived(hasCapability('hoxc'));
  const settings = $derived(hub.config.hoxc ?? {});

  let info = $state<HoxcInfo | undefined>();
  let checking = $state(false);
  async function check() {
    checking = true;
    info = await invoke<HoxcInfo>('hoxc_info').catch(() => undefined);
    checking = false;
  }
  onMount(check);

  /** Set one field; empty text and default switches (on) are left out, and so is an empty `[hoxc]`. */
  function save<K extends keyof HoxcSettings>(field: K, v: HoxcSettings[K]) {
    edit(
      (c) => {
        const h: HoxcSettings = { ...c.hoxc, [field]: v };
        if (!h.url) delete h.url;
        if (!h.pin) delete h.pin;
        if (h.popup !== false) delete h.popup;
        if (h.status !== false) delete h.status;
        if (Object.keys(h).length) c.hoxc = h;
        else delete c.hoxc;
      },
      { label: 'hox-commander settings' },
    );
    // The service reconnects with the new settings after the config is saved.
    if (field === 'url' || field === 'pin') setTimeout(check, 2000);
  }

  const status = $derived.by((): { dot: 'success' | 'danger' | 'off'; label: string; help: string } => {
    if (!hub.online) return { dot: 'off', label: 'Service stopped', help: 'Start the service to connect to hox-commander' };
    if (!supported) return { dot: 'off', label: 'Not supported', help: 'The running service is too old for hox-commander. Update masterhubd.' };
    if (!info) return { dot: 'off', label: 'Unknown', help: 'Could not ask the service' };
    if (info.connected) {
      const sessions = `${info.active} active ${info.active === 1 ? 'session' : 'sessions'}${info.attention ? `, ${info.attention} waiting for you` : ''}`;
      const where = [info.url, info.device ? `as ${info.device}` : ''].filter(Boolean).join(' ');
      return { dot: 'success', label: 'Connected', help: where ? `${where} · ${sessions}` : sessions };
    }
    return { dot: 'danger', label: 'Not connected', help: info.error ?? (info.url ? `Could not reach ${info.url}` : 'Set the hub address') };
  });
</script>

<Page title="hox-commander" about="Answer permission prompts, send quick replies, start sessions and watch usage limits of your hox-commander agent sessions from the keypad and the dial.">
  <section>
    <SectionLabel as="h3">Status</SectionLabel>
    <Row label={status.label} help={status.help}>
      <StatusDot status={status.dot} />
      <Button icon={RotateCw} disabled={checking} onclick={check}>Check again</Button>
    </Row>
  </section>
  <section>
    <SectionLabel as="h3">Connection</SectionLabel>
    <p class="t-small muted">The hub knows this computer by its Tailscale identity, so no token is needed. Leave the address empty to use the one hox-commander itself uses here.</p>
    <div class="fields">
      <TextField
        label="Hub address"
        mono
        value={settings.url ?? ''}
        placeholder={info?.url ?? 'From hox-commander'}
        help="Default: HOXC_HUB_URL, else hub_url in ~/.config/hoxc/desktop.toml or runner.toml"
        onchange={(e) => save('url', e.currentTarget.value.trim() || undefined)}
      />
      <TextField label="PIN" type="password" autocomplete="off" value={settings.pin ?? ''} placeholder="Only if the hub asks for one" onchange={(e) => save('pin', e.currentTarget.value.trim() || undefined)} />
    </div>
  </section>
  <section>
    <SectionLabel as="h3">On the hub</SectionLabel>
    <Row label="Show prompts on the keypad" help="Permission prompts and questions take over the keypad's top row and the dial as they come">
      <Toggle title="Show prompts on the keypad" checked={settings.popup !== false} onchange={(v) => save('popup', v)} />
    </Row>
    <Row label="Show sessions on the Base light" help="hox-commander sessions count in the Base status light, like Claude Code sessions">
      <Toggle title="Show sessions on the Base light" checked={settings.status !== false} onchange={(v) => save('status', v)} />
    </Row>
  </section>
  <Banner kind="info">The PIN is stored in plain text in your config file, like the rest of your settings. It is left out of exports.</Banner>
</Page>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }
  p {
    margin: 0;
  }
  .fields {
    display: grid;
    gap: var(--space-3);
    max-width: 420px;
  }
</style>
