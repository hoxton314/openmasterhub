<!-- Settings › Home Assistant: its address and a long-lived access token, and whether the service is connected. Saved to [homeassistant]. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCw } from 'lucide-svelte';
  import { invoke } from '../../lib/backend';
  import { edit, hasCapability, hub } from '../../lib/hub.svelte';
  import type { HaInfo, HaSettings } from '../../lib/types';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import StatusDot from '../ui/StatusDot.svelte';
  import TextField from '../ui/TextField.svelte';
  import Page from './Page.svelte';
  import Row from './Row.svelte';

  const DEFAULT_URL = 'http://homeassistant.local:8123';
  const supported = $derived(hasCapability('homeassistant'));

  let info = $state<HaInfo | undefined>();
  let checking = $state(false);
  async function check() {
    checking = true;
    info = await invoke<HaInfo>('homeassistant_info').catch(() => undefined);
    checking = false;
  }
  onMount(check);

  /** Set one field; empty fields are left out, and so is an empty `[homeassistant]`. */
  function save(field: keyof HaSettings, v: string) {
    edit(
      (c) => {
        const h: HaSettings = { ...c.homeassistant, [field]: v || undefined };
        if (!h.url) delete h.url;
        if (!h.token) delete h.token;
        if (Object.keys(h).length) c.homeassistant = h;
        else delete c.homeassistant;
      },
      { label: 'Home Assistant settings' },
    );
    // The service reconnects with the new settings after the config is saved.
    setTimeout(check, 2000);
  }

  const status = $derived.by((): { dot: 'success' | 'danger' | 'off'; label: string; help: string } => {
    if (!hub.online) return { dot: 'off', label: 'Service stopped', help: 'Start the service to connect to Home Assistant' };
    if (!supported) return { dot: 'off', label: 'Not supported', help: 'The running service is too old for Home Assistant. Update masterhubd.' };
    if (!info) return { dot: 'off', label: 'Unknown', help: 'Could not ask the service' };
    const n = info.entities.length;
    const entities = `${n} ${n === 1 ? 'entity' : 'entities'}`;
    if (info.connected) return { dot: 'success', label: 'Connected', help: info.version ? `Home Assistant ${info.version} · ${entities}` : entities };
    return { dot: 'danger', label: 'Not connected', help: info.error ?? 'Set the address and an access token' };
  });
</script>

<Page title="Home Assistant" about="Toggle lights and switches, run scenes and scripts, dim lights from the dial or a fader, and show entity states on keys.">
  <section>
    <SectionLabel as="h3">Status</SectionLabel>
    <Row label={status.label} help={status.help}>
      <StatusDot status={status.dot} />
      <Button icon={RotateCw} disabled={checking} onclick={check}>Check again</Button>
    </Row>
  </section>
  <section>
    <SectionLabel as="h3">Connection</SectionLabel>
    <p class="t-small muted">In Home Assistant: your profile → Security → Long-lived access tokens → Create token</p>
    <div class="fields">
      <TextField label="Address" mono value={hub.config.homeassistant?.url ?? ''} placeholder={DEFAULT_URL} help="Default {DEFAULT_URL}; a local http:// address (https is not supported yet)" onchange={(e) => save('url', e.currentTarget.value.trim())} />
      <TextField label="Access token" type="password" autocomplete="off" value={hub.config.homeassistant?.token ?? ''} placeholder="Long-lived access token" onchange={(e) => save('token', e.currentTarget.value.trim())} />
    </div>
  </section>
  <Banner kind="info">The token is stored in plain text in your config file, like the rest of your settings. It can do anything your Home Assistant user can.</Banner>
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
