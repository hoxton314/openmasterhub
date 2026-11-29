<!-- Settings › Service: status and restart, what starts with the session (service, app in the tray, game modes), the log. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCw } from 'lucide-svelte';
  import { hub, toast } from '../../lib/hub.svelte';
  import Button from '../ui/Button.svelte';
  import LogView from '../ui/LogView.svelte';
  import SectionLabel from '../ui/SectionLabel.svelte';
  import StatusDot from '../ui/StatusDot.svelte';
  import Toggle from '../ui/Toggle.svelte';
  import { openPath, run } from './actions';
  import Page from './Page.svelte';
  import Row from './Row.svelte';

  type Item = 'service' | 'games' | 'app';
  const ITEMS: { item: Item; label: string; help: string }[] = [
    { item: 'service', label: 'Start the service with my session', help: 'Starts masterhubd when you log in, so the hub is ready' },
    { item: 'app', label: 'Start the app in the tray', help: 'Opens the app at login with only its tray icon, for setups and shortcuts' },
    { item: 'games', label: 'Start game modes with my session', help: 'Starts masterhub-games when you log in; it waits until a game mode is on' },
  ];

  // Shown as on (and disabled) until the real value arrives.
  let autostart = $state<Record<Item, boolean>>({ service: true, games: true, app: true });
  let loaded = $state(false);
  let logDir = $state('');
  let lines = $state<string[]>([]);

  async function refresh() {
    const values = await Promise.all(ITEMS.map(({ item }) => run<boolean>('autostart', { item })));
    ITEMS.forEach(({ item }, i) => (autostart[item] = values[i] ?? false));
    loaded = true;
    logDir = (await run<string>('service_log_dir')) ?? '';
    lines = (await run<string[]>('service_log', { lines: 40 })) ?? [];
  }
  onMount(refresh);

  async function setAutostart(item: Item, on: boolean) {
    autostart[item] = on;
    await run('set_autostart', { item, on }, 'Could not change autostart');
    // Show what actually happened (a failed change snaps back).
    autostart[item] = (await run<boolean>('autostart', { item })) ?? autostart[item];
  }
  async function restart() {
    await run('restart_service', undefined, 'Could not restart the service');
    toast('Restarting the service');
    setTimeout(refresh, 1500);
  }
</script>

<Page title="Service" about="masterhubd is the background service that talks to the hub. The app only edits your config.">
  <section>
    <SectionLabel as="h3">Status</SectionLabel>
    <Row label={hub.online ? 'Service running' : 'Service stopped'} help={hub.online ? `${hub.modules.length} modules connected` : 'Settings still work; the hub does not follow your changes'}>
      <StatusDot status={hub.online ? 'success' : 'danger'} />
      <Button icon={RotateCw} onclick={restart}>Restart service</Button>
    </Row>
  </section>
  <section>
    <SectionLabel as="h3">Start with my session</SectionLabel>
    {#each ITEMS as { item, label, help } (item)}
      <Row {label} {help}>
        <Toggle title={label} checked={autostart[item]} disabled={!loaded} onchange={(on) => setAutostart(item, on)} />
      </Row>
    {/each}
  </section>
  <section>
    <SectionLabel as="h3">Log</SectionLabel>
    {#if logDir}<p class="t-small muted"><code>{logDir}</code></p>{/if}
    <LogView {lines} onopenfolder={logDir ? () => openPath(logDir) : undefined} />
  </section>
</Page>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }
  p {
    margin: 0;
  }
</style>
