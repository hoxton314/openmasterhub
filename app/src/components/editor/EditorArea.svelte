<!--
  The editor: setup-aware sidebar, topbar, hub canvas with banners and status line, inspector.
  Profile settings (S20) and pages and folders (S21) are sub-routes that replace the canvas
  and inspector and keep the sidebar.
-->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { orderBases } from '../../lib/baseOrder';
  import { edit, hasCapability, hub, isEditingLive } from '../../lib/hub.svelte';
  import { facingOf, orientationOf, setOrientation, withFacing, type Facing } from '../../lib/orientation';
  import { ui } from '../../lib/ui.svelte';
  import Inspector from '../inspector/Inspector.svelte';
  import PagesFolders from '../profiles/PagesFolders.svelte';
  import ProfileSettings from '../profiles/ProfileSettings.svelte';
  import { hardwareIssue, vendorApp, type VendorApp } from '../status/hardware.svelte';
  import HardwareState from '../status/HardwareState.svelte';
  import Layout from '../shell/Layout.svelte';
  import Badge from '../ui/Badge.svelte';
  import Segmented from '../ui/Segmented.svelte';
  import HubCanvas from './HubCanvas.svelte';
  import NotLiveBanner, { showing } from './NotLiveBanner.svelte';
  import Sidebar from './Sidebar.svelte';
  import StatusLine from './StatusLine.svelte';
  import Topbar from './Topbar.svelte';

  const view = $derived(ui.route?.view);
  const sub = $derived(view === 'profile-settings' || view === 'pages');
  const banner = $derived(!isEditingLive() || showing.left > 0);

  // Hardware trouble (no modules, replug, firmware update, vendor app) replaces the canvas and inspector.
  let vendor = $state<VendorApp | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    const check = async () => (vendor = await vendorApp());
    check();
    timer = setInterval(check, 3000);
  });
  onDestroy(() => clearInterval(timer));
  const trouble = $derived(hardwareIssue(vendor));

  // Orientation at a glance: one switch, or one per Base numbered as on the canvas when several
  // are connected (and the service pins them one by one). A flipped layout stays flipped.
  const bases = $derived(orderBases(hub.modules, ui.baseOrder));
  const perBase = $derived(bases.length > 1 && hasCapability('base_orientation'));
  const rows = $derived<(string | undefined)[]>(perBase ? bases : [undefined]);
  const FACINGS: { value: Facing; label: string; title?: string }[] = [
    { value: 'auto', label: 'Auto', title: "Follow the Base's tilt sensor" },
    { value: 'landscape', label: 'Horizontal' },
    { value: 'portrait', label: 'Vertical' },
  ];
  // One switch for one Base shows that Base's orientation, and setting it clears the Base's own.
  const only = $derived(bases.length === 1 ? bases[0] : undefined);
  function setFacing(facing: Facing, serial: string | undefined) {
    edit((c) => setOrientation(c, withFacing(orientationOf(c, serial ?? only), facing), serial, only), { label: 'orientation' });
  }

  // The 3D view loads three.js and the models only when it is first opened.
  // A failed load falls back here, not in the template's {:catch}: state can't change there.
  const load3d = () =>
    import('./HubCanvas3D.svelte').catch((err) => {
      fail3d(err, 'The 3D view could not load. Showing the hub in 2D.');
      throw err;
    });
  function fail3d(err: unknown, text = 'The 3D view needs WebGL, which is not available here. Showing the hub in 2D.') {
    console.warn('3D view unavailable', err);
    ui.setCanvasView('2d');
    ui.toast({ text, kind: 'warning' });
  }
</script>

{#if trouble && !sub}
  <Layout>
    {#snippet sidebar({ collapsed })}<Sidebar {collapsed} />{/snippet}
    {#snippet main()}<HardwareState />{/snippet}
  </Layout>
{:else if sub}
  <Layout>
    {#snippet sidebar({ collapsed })}<Sidebar {collapsed} />{/snippet}
    {#snippet main()}
      {#if view === 'profile-settings'}<ProfileSettings />{:else}<PagesFolders />{/if}
    {/snippet}
  </Layout>
{:else}
  <Layout>
    {#snippet sidebar({ collapsed })}<Sidebar {collapsed} />{/snippet}
    {#snippet topbar({ drawer })}<Topbar {drawer} />{/snippet}
    {#snippet main()}
      <div class="stage">
        {#if banner}<div class="banner"><NotLiveBanner /></div>{/if}
        <div class="canvas">
          <!-- Unseen for a while, the 3D view gives its video memory back; the flat one stands in until the window is focused. -->
          {#if ui.canvasView === '3d' && !ui.windowIdle}
            {#await load3d() then { default: HubCanvas3D }}<HubCanvas3D onfail={(err) => fail3d(err)} />{:catch}{/await}
          {:else}
            <HubCanvas />
          {/if}
          <div class="view-switch">
            <Segmented label="Canvas view" options={[{ value: '2d', label: '2D' }, { value: '3d', label: '3D' }]} value={ui.canvasView} onchange={(v) => ui.setCanvasView(v)} />
            {#each rows as serial, i (serial ?? '')}
              <div class="orientation">
                {#if serial}<span title="Base {i + 1} on the canvas"><Badge tone="accent">{i + 1}</Badge></span>{/if}
                <Segmented
                  label={serial ? `Orientation of Base ${i + 1}` : 'Orientation'}
                  value={facingOf(orientationOf(hub.config, serial ?? only))}
                  onchange={(v) => setFacing(v, serial)}
                  options={FACINGS} />
              </div>
            {/each}
          </div>
        </div>
        <StatusLine />
      </div>
    {/snippet}
    {#snippet inspector()}<Inspector />{/snippet}
  </Layout>
{/if}

<style>
  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background-color: var(--color-canvas);
    background-image: radial-gradient(var(--color-canvas-dot) 1px, transparent 1px);
    background-size: 20px 20px;
    background-position: center;
  }
  .canvas {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .view-switch {
    position: absolute;
    top: 12px;
    right: 12px;
    z-index: 6;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
  }
  .orientation {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .banner {
    padding: 12px 16px 0;
  }
</style>
