<!-- Under hox-commander actions and widgets while the service is not connected: why, and where to set it up. -->
<script lang="ts">
  import { ui } from '../../lib/ui.svelte';
  import type { HoxcInfo } from '../../lib/types';
  import Button from '../ui/Button.svelte';
  import Hint from './Hint.svelte';

  let { info }: { info: HoxcInfo | undefined } = $props();
</script>

{#if info && !info.connected}
  <div class="row">
    <Hint warn>hox-commander is not connected{info.error ? `: ${info.error}` : ''}. Names can still be typed.</Hint>
    <Button size="sm" variant="ghost" onclick={() => ui.go('settings', { view: 'hoxc' })}>hox-commander settings</Button>
  </div>
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
</style>
