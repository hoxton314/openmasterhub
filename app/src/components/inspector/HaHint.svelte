<!-- Under Home Assistant actions, widgets and conditions while the service is not connected: why, and where to set it up. -->
<script lang="ts">
  import { ui } from '../../lib/ui.svelte';
  import type { HaInfo } from '../../lib/types';
  import Button from '../ui/Button.svelte';
  import Hint from './Hint.svelte';

  let { info }: { info: HaInfo | undefined } = $props();
</script>

{#if info && !info.connected}
  <div class="row">
    <Hint warn>Home Assistant is not connected{info.error ? `: ${info.error}` : ''}. Entity ids can still be typed.</Hint>
    <Button size="sm" variant="ghost" onclick={() => ui.go('settings', { view: 'homeassistant' })}>Home Assistant settings</Button>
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
