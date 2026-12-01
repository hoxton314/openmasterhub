<!-- Credit plus source (Lib-Components): the project's own entries show the credit alone, community
  ones add a quiet outlined tag. No warning tone: everything in the Library is reviewed. -->
<script lang="ts">
  import { Users } from 'lucide-svelte';
  import type { Snippet } from 'svelte';
  import { isCommunity, type Author } from '../../lib/templates';
  import Credit from './Credit.svelte';

  /** `tag` off on cards, which carry the corner stripe instead. */
  let { author, max = 170, tag = true, children }: { author: Author | undefined; max?: number; tag?: boolean; children?: Snippet } = $props();
</script>

<div class="byline">
  <Credit {author} {max} />
  {#if tag && isCommunity(author)}
    <span class="tag" title="Community entry · reviewed by the maintainer" aria-label="Community entry, reviewed"><Users size={11} /><span>Community</span></span>
  {/if}
  {@render children?.()}
</div>

<style>
  .byline {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 24px;
    container-type: inline-size;
  }
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    height: 20px;
    padding: 0 7px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    color: var(--color-text-2);
    border: 1px solid var(--color-border-2);
    border-radius: var(--radius-pill, 999px);
  }
  /* Compact under 260 px (Lib-Components): the tag keeps its icon only, so the name stays whole. */
  @container (max-width: 260px) {
    .tag {
      padding: 0 5px;
    }
    .tag span {
      display: none;
    }
  }
</style>
