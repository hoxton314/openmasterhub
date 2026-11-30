// What the editor canvas shows, shared by the 2D (`HubCanvas`) and 3D (`HubCanvas3D`) views:
// where modules sit, their controls, what each control shows, who owns it, and its marker.
// Call `hubScene()` during component initialisation (it creates `$derived` state).

import { DIAL_PX, KNOB_PX, ROLLER_PX, boundsPx, faderBox, keyBox, layoutModules, type Box } from './geometry';
import { currentPage, currentProfile, displayKey, editor, flashKey, hub, isEditingLive } from './hub.svelte';
import { controlIn, ownerOf, profileByName, type ControlRef, type Owner } from './model';
import { previewOf } from './previews.svelte';
import { TARGET_DIAL, type Action, type ClaimInfo, type Face, type ModuleKind } from './types';
import type { MarkerKind } from '../components/ui/CanvasMarker.svelte';
import { ctlId, shortAction } from '../components/editor/controls';

export type Cfg = Face & { cw?: Action; ccw?: Action; press?: Action; away?: Action; toward?: Action; change?: Action };

export interface Ctl {
  id: string;
  ref: ControlRef;
  serial: string;
  kind: ModuleKind;
  /** Natural px box in its module. */
  box: Box;
  /** World px bounds. */
  bounds: Box;
  flash: string;
  /** Rotation of the module on screen, degrees: previews are drawn upright, the hub's own pictures are pre-rotated. */
  rot: number;
}

const owns = (cl: ClaimInfo, kind: ModuleKind) => {
  const o = cl.owns ?? {};
  switch (kind) {
    case 'keypad': return (o.keys?.length ?? 0) >= 15;
    case 'dial': return !!o.dial;
    case 'knob': return (o.knobs?.length ?? 0) >= 3;
    case 'roller': return (o.rollers?.length ?? 0) >= 2;
    case 'fader': return (o.faders?.length ?? 0) >= 5;
    default: return false;
  }
};

const NAMES: Record<string, string> = { key: 'Key', dial: 'Dial', knob: 'Knob', roller: 'Roller', fader: 'Fader' };

/** Accessible name of a control, e.g. "Key 3" or "Left roller". */
export const ctlLabel = (ref: ControlRef) =>
  ref.kind === 'roller' ? `${ref.side === 'left' ? 'Left' : 'Right'} roller` : 'index' in ref ? `${NAMES[ref.kind]} ${ref.index + 1}` : NAMES[ref.kind];

export function hubScene(pad: number) {
  const live = $derived(isEditingLive());
  const profile = $derived(currentProfile());
  const pageName = $derived(currentPage()?.name);
  const ctx = $derived({ profile: profile?.name ?? '', page: pageName, setup: editor.setup || undefined, claims: live ? hub.claims : [] });

  const layout = $derived(layoutModules(hub.modules, hub.state.rotation ?? 90, pad));

  const controls = $derived.by(() => {
    const out: Ctl[] = [];
    for (const { m, matrix } of layout.placed) {
      const add = (ref: ControlRef, box: Box, flashControl: string, flashIndex: number) =>
        out.push({ id: ctlId(ref), ref, serial: m.serial, kind: m.kind, box, bounds: boundsPx(matrix, box), flash: flashKey(m.serial, flashControl, flashIndex), rot: Math.round((Math.atan2(matrix[1], matrix[0]) * 180) / Math.PI) });
      if (m.kind === 'keypad') for (let i = 0; i < 15; i++) add({ kind: 'key', index: i }, keyBox(i), 'key', i);
      else if (m.kind === 'dial') add({ kind: 'dial' }, [DIAL_PX.cx - DIAL_PX.ring, DIAL_PX.cy - DIAL_PX.ring, DIAL_PX.ring * 2, DIAL_PX.ring * 2], 'dial', 0);
      else if (m.kind === 'knob') KNOB_PX.centers.forEach(([cx, cy], i) => add({ kind: 'knob', index: i }, [cx - KNOB_PX.r, cy - KNOB_PX.r, KNOB_PX.r * 2, KNOB_PX.r * 2], 'knob', i));
      else if (m.kind === 'roller') (['left', 'right'] as const).forEach((side, i) => add({ kind: 'roller', side }, ROLLER_PX[side], 'roller', i));
      else if (m.kind === 'fader') for (let i = 0; i < 5; i++) add({ kind: 'fader', index: i }, faderBox(i), 'fader', i);
    }
    return out;
  });
  const byModule = $derived.by(() => {
    const map = new Map<string, Ctl[]>();
    for (const c of controls) map.set(c.serial, [...(map.get(c.serial) ?? []), c]);
    return map;
  });

  function resolve(ref: ControlRef): { owner: Owner; cfg: Cfg | undefined } {
    const c = hub.config;
    const owner = ownerOf(c, ctx, ref, live ? hub.state.reason : undefined);
    const self = profileByName(c, ctx.profile);
    let cfg: unknown;
    if (owner.kind === 'pinned') cfg = owner.pinned;
    else if (owner.kind === 'profile') cfg = self && controlIn(self, ref, pageName);
    else if (owner.kind === 'base') {
      const base = profileByName(c, owner.profile);
      cfg = base && controlIn(base, ref, pageName, self);
    }
    return { owner, cfg: cfg as Cfg | undefined };
  }
  const info = $derived(new Map(controls.map((c) => [c.id, resolve(c.ref)])));

  /** Modules a claim holds as a whole: dashed outline and tag. */
  const claimed = $derived(
    new Map(
      layout.placed.flatMap(({ m }) => {
        const cl = ctx.claims.find((x) => x.active && owns(x, m.kind));
        return cl ? [[m.serial, cl] as const] : [];
      }),
    ),
  );

  return {
    get live() { return live; },
    get layout() { return layout; },
    get controls() { return controls; },
    get byModule() { return byModule; },
    get info() { return info; },
    get claimed() { return claimed; },
    /** The picture of a key or the dial: the hub's own while live, a preview otherwise. */
    picture(c: Ctl): string | undefined {
      if (live) return hub.displays[displayKey(c.serial, c.ref.kind === 'dial' ? TARGET_DIAL : c.ref.kind === 'key' ? c.ref.index : -1)];
      return previewOf(info.get(c.id)?.cfg);
    },
    /** The control's marker (pinned, integration, inherited), if any. */
    marker(c: Ctl): { kind: MarkerKind; title: string } | undefined {
      const o = info.get(c.id)?.owner;
      if (o?.kind === 'claim') return claimed.has(c.serial) ? undefined : { kind: 'integration', title: `${o.claim.name} owns this control` };
      if (o?.kind === 'pinned') return { kind: 'pinned', title: 'Pinned everywhere (Global)' };
      if (o?.kind === 'base') return { kind: 'inherited', title: `Inherited from ${o.profile} (base profile)` };
      return undefined;
    },
    knobCaption(id: string) {
      const cfg = info.get(id)?.cfg;
      return shortAction(cfg?.cw ?? cfg?.press ?? cfg?.ccw);
    },
    rollerCaption(id: string) {
      const cfg = info.get(id)?.cfg;
      return shortAction(cfg?.away ?? cfg?.toward);
    },
    cfgLabel: (id: string) => info.get(id)?.cfg?.label,
  };
}
