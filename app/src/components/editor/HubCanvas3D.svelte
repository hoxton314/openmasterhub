<!--
  The hub in 3D: the same modules, controls, pictures, markers and selection as the 2D canvas
  (`HubCanvas`), on models built from the real hardware (`tools/hub3d`). Drag to orbit,
  right-drag or Shift-drag to pan, wheel to zoom; click a control to select it. Tab focuses the
  canvas, arrows move between controls as they appear on screen. Calls `onfail` when WebGL is missing.
-->
<script module lang="ts">
  import type { Pose } from '../../lib/hub3d/scene';

  /** The last view's camera, for the one that follows it (e.g. once an idle window is focused again). */
  let last: Pose | undefined;
</script>

<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { hub, ledColor, selectOn, selectedOn } from '../../lib/hub.svelte';
  import { HubView3D, type Hit, type ViewPreset } from '../../lib/hub3d/scene';
  import { ctlLabel, hubScene } from '../../lib/hubScene.svelte';
  import { chosenTheme } from '../../lib/theme/theme.svelte';
  import { ui } from '../../lib/ui.svelte';
  import CanvasMarker, { type MarkerKind } from '../ui/CanvasMarker.svelte';
  import { neighbour, type Dir, type Spot } from './controls';

  let { onfail }: { onfail?: (err: unknown) => void } = $props();

  const scene = hubScene(0);

  let canvas: HTMLCanvasElement | undefined = $state();
  let box: HTMLElement | undefined = $state();
  let view: HubView3D | undefined = $state();
  let ready = $state(0);
  let loading = $state(true);
  let cw = $state(0);
  let ch = $state(0);

  onMount(() => {
    try {
      view = new HubView3D(canvas!, last);
    } catch (err) {
      onfail?.(err);
      return;
    }
    view.onchange = () => reproject();
  });

  // Selection outlines use the theme's accent (read once the theme's variables are applied).
  $effect(() => {
    void chosenTheme();
    const v = view;
    if (v && box) requestAnimationFrame(() => v.setAccent(getComputedStyle(box!).getPropertyValue('--color-accent')));
  });
  onDestroy(() => {
    last = view?.pose() ?? last;
    view?.dispose();
  });

  $effect(() => view?.resize(cw, ch));

  // Modules (re)placed when the layout changes.
  $effect(() => {
    if (!view) return;
    const specs = scene.layout.placed.map(({ m, matrix, unknown }) => ({ serial: m.serial, kind: m.kind, matrix, unknown }));
    view.setModules(specs).then(
      () => ((loading = false), ready++),
      (err) => onfail?.(err),
    );
  });

  // What every control shows.
  $effect(() => {
    if (!view || !ready) return;
    for (const c of scene.controls) {
      const kind = c.ref.kind;
      view.setControl(c.id, {
        picture: kind === 'key' || kind === 'dial' ? scene.picture(c) : undefined,
        pictureTurn: scene.pictureTurn(c),
        led: kind === 'knob' || kind === 'fader' ? ledColor(kind, c.ref.index, c.serial) : undefined,
        fader: kind === 'fader' ? hub.faders[`${c.serial}/${c.ref.index}`] : undefined,
        selected: selectedOn(c.serial, scene.target(c)),
        flash: hub.flashes[c.flash],
      });
    }
    view.setBaseLed(ledColor('base', 0));
    view.setModuleSelection(hub.selection.kind === 'module' ? hub.selection.serial : undefined);
  });

  // ─── markers and arrow-key spots, projected from the scene ───
  let projected = $state<Record<string, { cx: number; cy: number; rx: number; ty: number }>>({});
  let queued = false;
  function reproject() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      if (!view) return;
      const out: typeof projected = {};
      for (const c of scene.controls) {
        const p = view.project(c.id);
        if (p && !p.behind) out[c.id] = p;
      }
      projected = out;
    });
  }
  $effect(() => {
    void scene.controls;
    void ready;
    reproject();
  });

  const markers = $derived.by(() => {
    const out: { id: string; kind: MarkerKind; title: string; x: number; y: number }[] = [];
    for (const c of scene.controls) {
      const mk = scene.marker(c);
      const p = projected[c.id];
      if (mk && p) out.push({ id: c.id, ...mk, x: p.rx, y: p.ty });
    }
    return out;
  });
  const spots = $derived<Spot[]>(scene.controls.filter((c) => projected[c.id]).map((c) => ({ id: c.id, serial: c.serial, sel: scene.target(c), group: scene.group(c), cx: projected[c.id].cx, cy: projected[c.id].cy })));
  const selectedCtl = $derived(scene.controls.find((c) => selectedOn(c.serial, c.ref)));

  // ─── pointer: click selects (a drag orbits), hover highlights ───
  let down: { x: number; y: number; t: number } | undefined;
  let hovering = $state(false);
  function pointerdown(e: PointerEvent) {
    down = { x: e.clientX, y: e.clientY, t: performance.now() };
  }
  function pointerup(e: PointerEvent) {
    if (!down || !view || e.button !== 0) return;
    const moved = Math.hypot(e.clientX - down.x, e.clientY - down.y);
    down = undefined;
    if (moved > 4) return;
    select(view.pick(e.clientX, e.clientY));
  }
  function select(hit: Hit | undefined) {
    // By id: a turned keypad's hardware key is another key in the config.
    const ctl = hit?.id ? scene.controls.find((c) => c.id === hit.id) : undefined;
    if (hit) selectOn(hit.serial, (ctl && scene.target(ctl)) ?? hit.ref ?? { kind: 'module', serial: hit.serial });
    else hub.selection = { kind: 'none' };
  }
  let hoverFrame = 0;
  function pointermove(e: PointerEvent) {
    if (e.buttons || !view) return;
    cancelAnimationFrame(hoverFrame);
    hoverFrame = requestAnimationFrame(() => {
      const hit = view?.pick(e.clientX, e.clientY);
      view?.setHover(hit);
      hovering = !!hit;
    });
  }
  function pointerleave() {
    cancelAnimationFrame(hoverFrame);
    view?.setHover(undefined);
    hovering = false;
  }
  function dblclick(e: MouseEvent) {
    if (ui.layout.inspectorDrawer && view?.pick(e.clientX, e.clientY)) ui.drawer = true;
  }
  function keydown(e: KeyboardEvent) {
    const dir = ({ ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' } as Record<string, Dir>)[e.key];
    if (dir) {
      e.preventDefault();
      const from = selectedCtl?.id ?? spots.find((s) => s.sel.kind === 'key')?.id ?? spots[0]?.id;
      if (!from) return;
      const next = selectedCtl ? neighbour(spots, from, dir) : spots.find((s) => s.id === from);
      if (next) selectOn(next.serial, next.sel);
    } else if (e.key === 'Escape' && hub.selection.kind !== 'none') {
      hub.selection = { kind: 'none' };
    }
  }

  const presets: { id: ViewPreset; label: string }[] = [
    { id: 'angled', label: 'Angled' },
    { id: 'top', label: 'Top' },
    { id: 'front', label: 'Front' },
  ];
</script>

<div class="fit" bind:this={box} bind:clientWidth={cw} bind:clientHeight={ch}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <canvas
    bind:this={canvas}
    class:pointer={hovering}
    tabindex="0"
    aria-label="Hub in 3D. {selectedCtl ? `${ctlLabel(selectedCtl.ref)} selected. ` : ''}Arrow keys move between controls."
    onpointerdown={pointerdown}
    onpointerup={pointerup}
    onpointermove={pointermove}
    onpointerleave={pointerleave}
    ondblclick={dblclick}
    onkeydown={keydown}
  ></canvas>

  {#each markers as mk (mk.id)}
    <span class="mark" style="left:{mk.x}px;top:{mk.y}px"><CanvasMarker kind={mk.kind} title={mk.title} size={18} inline /></span>
  {/each}

  {#if loading}<div class="loading">Loading the 3D hub…</div>{/if}

  <div class="presets" role="group" aria-label="Camera">
    {#each presets as p (p.id)}
      <button type="button" onclick={() => view?.view(p.id)}>{p.label}</button>
    {/each}
  </div>
</div>

<style>
  .fit {
    position: relative;
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    outline: none;
    cursor: grab;
    touch-action: none;
  }
  canvas:active {
    cursor: grabbing;
  }
  canvas.pointer {
    cursor: pointer;
  }
  canvas:focus-visible {
    box-shadow: inset 0 0 0 2px var(--color-accent);
  }
  .mark {
    position: absolute;
    z-index: 5;
    display: grid;
    transform: translate(-50%, -50%);
    pointer-events: auto;
  }
  .loading {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font: 400 12px / 1 var(--type-body-family);
    color: var(--color-text-3);
    pointer-events: none;
  }
  .presets {
    position: absolute;
    left: 12px;
    bottom: 12px;
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--color-sunken);
    border: var(--field-border);
    border-radius: var(--radius-control);
  }
  .presets button {
    padding: 4px 8px;
    border: 0;
    border-radius: calc(var(--radius-control) - 2px);
    background: transparent;
    color: var(--color-text-2);
    font: 500 11px / 1 var(--type-body-family);
    cursor: pointer;
  }
  .presets button:hover {
    background: var(--color-surface);
  }
</style>
