<!-- The source mark of a community card: a quiet stripe across the top right corner. The card
  must be `position: relative`. Everything in the Library is reviewed, so no warning tone. -->
<script lang="ts">
  import { isCommunity, type Author } from '../../lib/templates';

  let { author }: { author: Author | undefined } = $props();
</script>

{#if isCommunity(author)}
  <span class="corner"><span class="stripe">Community</span></span>
{/if}

<style>
  .corner {
    position: absolute;
    top: -1px;
    right: -1px;
    z-index: 1;
    width: 96px;
    height: 96px;
    overflow: hidden;
    pointer-events: none;
    border-top-right-radius: inherit;
  }
  .stripe {
    position: absolute;
    top: 25px;
    right: -36px;
    width: 140px;
    height: 18px;
    font-size: 9.5px;
    font-weight: 600;
    line-height: 18px;
    letter-spacing: 0.06em;
    text-align: center;
    text-transform: uppercase;
    color: var(--color-accent);
    background: var(--color-accent-soft);
    box-shadow: 0 0 0 1px var(--color-border);
    transform: rotate(45deg);
  }
</style>
