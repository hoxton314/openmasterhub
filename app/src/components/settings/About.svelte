<!-- Settings › About: version, the update notice and its switches, licence, source. -->
<script lang="ts">
  import { ExternalLink, RefreshCw } from 'lucide-svelte';
  import pkg from '../../../package.json';
  import { hasCapability } from '../../lib/hub.svelte';
  import { invoke } from '../../lib/backend';
  import { onMount } from 'svelte';
  import { ago } from '../../lib/templates/sync.svelte';
  import { checkForUpdates, setUpdateExperimental, setUpdateNotify, showUpdate, updates } from '../../lib/updates.svelte';
  import Toggle from '../ui/Toggle.svelte';
  import Button from '../ui/Button.svelte';
  import Chip from '../ui/Chip.svelte';
  import Page from './Page.svelte';
  import Row from './Row.svelte';
  import { openPath } from './actions';

  const SOURCE = 'https://github.com/hoxton314/openmasterhub';
  let service = $state<string | undefined>();
  onMount(async () => {
    if (!hasCapability('system_info')) return;
    const info = await invoke<{ version?: string }>('system_info').catch(() => undefined);
    service = info?.version;
  });

  const checkLine = $derived(
    updates.status === 'checking'
      ? 'Checking…'
      : updates.status === 'error'
        ? `Could not check (${updates.error})`
        : updates.latest
          ? `Version ${updates.latest.version} is available`
          : updates.checked
            ? `You have the newest version · checked ${ago(updates.checked)}`
            : 'Not checked yet',
  );
</script>

<Page title="About" about="An open driver, service and editor for the Cooler Master MasterHUB. Not affiliated with Cooler Master.">
  <div class="list">
    <Row label="OpenMasterHUB"><Chip variant="neutral" icon={null}>{pkg.version}</Chip></Row>
    {#if service}<Row label="Service (masterhubd)"><Chip variant="neutral" icon={null}>{service}</Chip></Row>{/if}
    <Row label="Notify about the newest version" help="Asks GitHub for the project's releases when the app starts. It only tells you; nothing installs by itself.">
      <Toggle title="Notify about the newest version" checked={updates.notify} onchange={setUpdateNotify} />
    </Row>
    {#if updates.notify}
      <Row label="Notify about the newest experimental version" help="Also offers betas: newer features, less tested.">
        <Toggle title="Notify about the newest experimental version" checked={updates.experimental} onchange={setUpdateExperimental} />
      </Row>
      <Row label="Updates" help={checkLine}>
        {#if updates.latest}<Button size="sm" variant="primary" onclick={showUpdate}>See what is new</Button>{/if}
        <Button size="sm" icon={RefreshCw} disabled={updates.status === 'checking'} onclick={() => checkForUpdates(true)}>Check now</Button>
      </Row>
    {/if}
    <Row label="Licence" help="Free to use, change and share"><Chip variant="outline" icon={null}>MIT</Chip></Row>
    <Row label="Source code" help={SOURCE}>
      <Button size="sm" icon={ExternalLink} onclick={() => openPath(SOURCE)}>Open</Button>
    </Row>
  </div>
</Page>

<style>
  .list {
    display: grid;
  }
</style>
