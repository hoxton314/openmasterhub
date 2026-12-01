<!-- The update notice (mounted once by App): a newer release exists. It names the version, shows
  the release notes as text and opens the release page; it installs nothing. -->
<script lang="ts">
  import { ExternalLink } from 'lucide-svelte';
  import pkg from '../../../package.json';
  import { noteLines } from '../../lib/updates';
  import { dismissUpdate, updates } from '../../lib/updates.svelte';
  import { ui } from '../../lib/ui.svelte';
  import { openPath } from '../settings/actions';
  import Button from '../ui/Button.svelte';
  import Chip from '../ui/Chip.svelte';
  import Dialog from '../ui/Dialog.svelte';

  const r = $derived(updates.latest);
  const notes = $derived(r ? noteLines(r.notes) : []);
  const date = $derived(r?.published ? new Date(r.published).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : undefined);

  function open() {
    if (!r) return;
    void openPath(r.url);
    dismissUpdate();
  }
</script>

<!-- Waits behind the first-run guide and other dialogs. -->
{#if updates.open && r && !ui.firstRun && !ui.dialog && !ui.newProfile}
  <Dialog title="OpenMasterHUB {r.version} is available" subtitle="You have {pkg.version}{date ? ` · released ${date}` : ''}" width={520} onclose={() => dismissUpdate()}>
    <div class="notice">
      {#if r.experimental}
        <div class="exp">
          <Chip variant="warning">Experimental</Chip>
          <span>A test version: it can have bugs the stable version does not.</span>
        </div>
      {/if}
      {#if notes.length}
        <div class="notes" tabindex="-1">
          {#each notes as n}
            {#if n.kind === 'heading'}<h3>{n.text}</h3>{:else if n.kind === 'item'}<p class="item">{n.text}</p>{:else}<p>{n.text}</p>{/if}
          {/each}
        </div>
      {/if}
      <p class="how">The release page has the installer. You can turn this notice off in Settings › About.</p>
    </div>
    {#snippet footer()}
      <span class="skip"><Button variant="ghost" onclick={() => dismissUpdate(true)}>Skip this version</Button></span>
      <Button onclick={() => dismissUpdate()}>Later</Button>
      <Button variant="primary" iconRight={ExternalLink} onclick={open}>Open release page</Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .notice {
    display: grid;
    gap: 12px;
    min-width: 0;
  }
  .exp {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
  }
  .notes {
    display: grid;
    gap: 4px;
    max-height: 260px;
    overflow-y: auto;
    padding: 10px 12px;
    font-size: 12.5px;
    line-height: 1.5;
    background: var(--color-sunken);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-well, 8px);
    user-select: text;
  }
  h3,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  h3 {
    margin-top: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--color-text-1);
  }
  h3:first-child {
    margin-top: 0;
  }
  .item {
    position: relative;
    padding-left: 14px;
  }
  .item::before {
    content: '•';
    position: absolute;
    left: 3px;
    color: var(--color-text-3);
  }
  .how {
    font-size: 12px;
    color: var(--color-text-3);
  }
  .skip {
    margin-right: auto;
  }
</style>
