<!-- The credit of a template or integration (Lib-Components): avatar, author name and what a click
  does. A click opens the author's link (the GitHub profile by default) or copies their nickname
  on a service such as Discord; with neither it is plain text. Its own focus stop on a card. -->
<script lang="ts">
  import { Check, Copy, ExternalLink } from 'lucide-svelte';
  import { creditAction, isCommunity, OFFICIAL, type Author } from '../../lib/templates';
  import { openPath } from '../settings/actions';

  let { author, max = 170 }: { author: Author | undefined; max?: number } = $props();

  const name = $derived(author?.name ?? OFFICIAL);
  const action = $derived(creditAction(author));
  const letter = $derived([...name.trim()][0]?.toUpperCase() ?? '?');
  let copied = $state(false);

  async function run(e: MouseEvent) {
    e.stopPropagation();
    if (!action) return;
    if (action.kind === 'open') return void openPath(action.url);
    try {
      await navigator.clipboard.writeText(action.text);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      // No clipboard: the tooltip still shows the name to type.
    }
  }
  const hint = $derived(!action ? name : copied && action.kind === 'copy' ? `Copied ${action.text}` : `${action.kind === 'open' ? 'Open' : 'Copy'} ${action.hint}`);
</script>

{#snippet inner()}
  {#if isCommunity(author)}
    <span class="avatar" aria-hidden="true">{letter}</span>
  {:else}
    <span class="avatar tile" aria-hidden="true">{#each [1, 1, 0.5, 1, 0.5, 1, 0.5, 1, 1] as o}<i style="opacity:{o}"></i>{/each}</span>
  {/if}
  <span class="name">{name}</span>
{/snippet}

{#if action}
  <button type="button" class="credit" class:copied style="max-width:{max}px" title={hint} aria-label="{name}, author. {hint}" onclick={run}>
    {@render inner()}
    <span class="icon">{#if copied}<Check size={12} />{:else if action.kind === 'open'}<ExternalLink size={12} />{:else}<Copy size={12} />{/if}</span>
  </button>
{:else}
  <span class="credit plain" style="max-width:{max}px" title={name}>{@render inner()}</span>
{/if}

<style>
  .credit {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    min-width: 0;
    padding: 0 6px 0 3px;
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    text-align: left;
    color: var(--color-text-2);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm, 6px);
  }
  .plain {
    padding-right: 4px;
    cursor: default;
  }
  button.credit {
    cursor: pointer;
  }
  button.credit:hover {
    color: var(--color-text-1);
    background: var(--color-raised);
  }
  button.credit:hover .name {
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  button.credit:active,
  .copied {
    color: var(--color-text-1);
    background: var(--color-accent-soft);
  }
  .avatar {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 18px;
    height: 18px;
    font-size: 10px;
    font-weight: 700;
    color: var(--color-text-1);
    background: var(--color-raised);
    border-radius: var(--radius-pill, 999px);
    box-shadow: inset 0 0 0 1px var(--color-border);
  }
  /* The project's own entries carry its mark. */
  .tile {
    display: grid;
    grid-template-columns: repeat(3, 3px);
    gap: 1px;
    align-content: center;
    justify-content: center;
    background: var(--color-accent-fill);
    border-radius: 5px;
    box-shadow: none;
  }
  .tile i {
    width: 3px;
    height: 3px;
    background: #fff;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon {
    display: flex;
    flex: none;
    color: var(--color-text-3);
  }
  .copied .icon {
    color: var(--color-success);
  }
</style>
