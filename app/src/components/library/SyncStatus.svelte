<!-- The Library's sync box (Lib-Components, four states): where the templates come from, when they
  were last fetched, Check now and the switch. -->
<script lang="ts">
  import { CircleCheck, CircleOff, CloudOff, LoaderCircle, RefreshCw } from 'lucide-svelte';
  import { ago, library, setLibrarySync, syncLibrary } from '../../lib/templates/sync.svelte';
  import Button from '../ui/Button.svelte';
  import Toggle from '../ui/Toggle.svelte';

  const SOURCE = 'From the project’s GitHub repository';
  const day = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short' });
  const state = $derived(!library.enabled ? 'off' : library.status === 'checking' ? 'checking' : library.status === 'error' ? 'error' : 'ok');
  const view = $derived(
    {
      off: { icon: CircleOff, title: 'Sync is off', sub: library.checked ? `Showing templates from the last sync, ${day(library.checked)}` : 'Showing the templates that came with the app' },
      checking: { icon: LoaderCircle, title: 'Checking…', sub: SOURCE },
      error: { icon: CloudOff, title: `Could not check (${library.error})`, sub: library.checked ? `Last synced ${ago(library.checked)}` : 'Showing the templates that came with the app' },
      ok: { icon: CircleCheck, title: library.checked ? `Synced ${ago(library.checked)}` : 'Not synced yet', sub: SOURCE },
    }[state],
  );
</script>

<div class="sync {state}" role="status">
  <span class="icon"><view.icon size={16} /></span>
  <div class="text">
    <span class="title" title={view.title}>{view.title}</span>
    <span class="sub" title={view.sub}>{view.sub}</span>
  </div>
  {#if library.enabled}
    <Button size="sm" icon={RefreshCw} disabled={state === 'checking'} onclick={() => syncLibrary(true)}>Check now</Button>
  {/if}
  <span class="rule"></span>
  <span class="switch"><Toggle label="Sync templates" title="Ask GitHub for new templates when the app starts and when you open the library" checked={library.enabled} onchange={setLibrarySync} /></span>
</div>

<style>
  .sync {
    display: flex;
    align-items: center;
    gap: 12px;
    max-width: 100%;
    padding: 8px 12px;
    background: var(--color-surface);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
  }
  .icon {
    display: flex;
    flex: none;
    color: var(--color-success);
  }
  .off .icon,
  .checking .icon {
    color: var(--color-text-3);
  }
  .error .icon {
    color: var(--color-warning);
  }
  .checking .icon :global(svg) {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .text {
    display: flex;
    flex-direction: column;
    width: 230px;
    min-width: 0;
    flex: 0 1 230px;
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--color-text-1);
  }
  .sub {
    font-size: 11.5px;
    color: var(--color-text-2);
  }
  .rule {
    flex: none;
    width: 1px;
    height: 24px;
    background: var(--color-border);
  }
  .switch {
    flex: none;
    font-size: 12px;
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: reduce) {
    .checking .icon :global(svg) {
      animation: none;
    }
  }
</style>
