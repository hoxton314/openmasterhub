<!-- Settings › OBS: where OBS Studio's websocket server listens, and whether the service is connected. Saved to [obs]. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCw } from 'lucide-svelte';
  import { invoke } from '../../lib/backend';
  import { edit, hasCapability, hub } from '../../lib/hub.svelte';
  import type { ObsInfo, ObsSettings } from '../../lib/types';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import StatusDot from '../ui/StatusDot.svelte';
  import TextField from '../ui/TextField.svelte';
  import Page from './Page.svelte';
  import Row from './Row.svelte';

  const DEFAULT_URL = 'ws://127.0.0.1:4455';
  const supported = $derived(hasCapability('obs'));

  let info = $state<ObsInfo | undefined>();
  let checking = $state(false);
  async function check() {
    checking = true;
    info = await invoke<ObsInfo>('obs_info').catch(() => undefined);
    checking = false;
  }
  onMount(check);

  /** Set one field; empty fields are left out, and so is an empty `[obs]`. */
  function save(field: keyof ObsSettings, v: string) {
    edit(
      (c) => {
        const o: ObsSettings = { ...c.obs, [field]: v || undefined };
        if (!o.url) delete o.url;
        if (!o.password) delete o.password;
        if (Object.keys(o).length) c.obs = o;
        else delete c.obs;
      },
      { label: 'OBS settings' },
    );
    // The service reconnects with the new settings after the config is saved.
    setTimeout(check, 1500);
  }

  const status = $derived.by((): { dot: 'success' | 'danger' | 'off'; label: string; help: string } => {
    if (!hub.online) return { dot: 'off', label: 'Service stopped', help: 'Start the service to connect to OBS' };
    if (!supported) return { dot: 'off', label: 'Not supported', help: 'The running service is too old for OBS. Update masterhubd.' };
    if (!info) return { dot: 'off', label: 'Unknown', help: 'Could not ask the service' };
    const scenes = `${info.scenes.length} ${info.scenes.length === 1 ? 'scene' : 'scenes'}`;
    if (info.connected) return { dot: 'success', label: 'Connected', help: info.version ? `OBS ${info.version} · ${scenes}` : scenes };
    return { dot: 'danger', label: 'Not connected', help: info.error ?? 'Is OBS running, with its WebSocket server on?' };
  });
</script>

<Page title="OBS" about="Switch scenes, start recording or streaming and mute sources in OBS Studio (28 or newer) from keys, the dial, knobs and faders.">
  <section>
    <SectionLabel as="h3">Status</SectionLabel>
    <Row label={status.label} help={status.help}>
      <StatusDot status={status.dot} />
      <Button icon={RotateCw} disabled={checking} onclick={check}>Check again</Button>
    </Row>
  </section>
  <section>
    <SectionLabel as="h3">WebSocket server</SectionLabel>
    <p class="t-small muted">In OBS: Tools → WebSocket Server Settings → Enable</p>
    <div class="fields">
      <TextField label="URL" mono value={hub.config.obs?.url ?? ''} placeholder={DEFAULT_URL} help="Default {DEFAULT_URL}" onchange={(e) => save('url', e.currentTarget.value.trim())} />
      <TextField label="Password" type="password" autocomplete="off" value={hub.config.obs?.password ?? ''} placeholder="No password" help="Server Password in OBS, when authentication is on" onchange={(e) => save('password', e.currentTarget.value)} />
    </div>
  </section>
  <Banner kind="info">The password is stored in plain text in your config file, like the rest of your settings.</Banner>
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
