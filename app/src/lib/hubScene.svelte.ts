// What the editor canvas shows, shared by the 2D (`HubCanvas`) and 3D (`HubCanvas3D`) views:
// where modules sit, their controls, what each control shows, who owns it, and its marker.
// Call `hubScene()` during component initialisation (it creates `$derived` state).

import { ui } from './ui.svelte';
import { DIAL_PX, KNOB_PX, ROLLER_PX, boundsPx, faderBox, keyBox, layoutModules, type Box } from './geometry';
import { currentPage, currentProfile, displayKey, editor, flashKey, hub, isEditingLive } from './hub.svelte';
import { controlIn, laneOf, ownerOf, profileByName, type ControlRef, type Lane, type Owner } from './model';
import { cellOf, isMerged, spanOf } from './merge';
import { previewOf, type Part } from './previews.svelte';
import { TARGET_DIAL, type Action, type ClaimInfo, type Face, type KeyConfig, type ModuleKind } from './types';
import type { MarkerKind } from '../components/ui/CanvasMarker.svelte';
import { moduleCtlId, shortAction } from '../components/editor/controls';

export type Cfg = Face & { cw?: Action; ccw?: Action; press?: Action; away?: Action; toward?: Action; change?: Action };

export interface Ctl {
  /** Unique per module, by hardware position (as the 3D view names its controls). */
  id: string;
  /** The control as the config numbers it (keys of a turned keypad count from the far corner). */
  ref: ControlRef;
  /** Display target on the hardware (keys and the dial), for the hub's own pictures. */
  target: number;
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
  /** Modules with controls of their own in the edited profile, by serial. */
  const lanes = $derived(
    new Map(hub.modules.flatMap((m) => {
      const l = laneOf(hub.config, ctx.profile, m.serial, m.kind);
      return l ? [[m.serial, l] as const] : [];
    })),
  );
  /** The page shown by modules with the profile's pages, while a module's own page is edited. */
  const sharedPage = $derived.by(() => {
    if (!lanes.has(editor.module)) return pageName;
    const pages = [...(profile?.page ?? []), ...(profile?.folder ?? [])];
    return (pages.find((p) => p.name === editor.page) ?? profile?.page?.[0])?.name;
  });

  const layout = $derived(layoutModules(hub.modules, hub.state.rotation ?? 90, pad, true, ui.baseOrder));

  const controls = $derived.by(() => {
    const out: Ctl[] = [];
    for (const { m, matrix } of layout.placed) {
      const add = (hw: ControlRef, box: Box, flashControl: string, flashIndex: number) => {
        // Keys of a keypad facing the other way from the first one count from the far corner.
        const ref: ControlRef = hw.kind === 'key' && m.key_turn === 180 ? { kind: 'key', index: 14 - hw.index } : hw;
        const target = hw.kind === 'key' ? hw.index : hw.kind === 'dial' ? TARGET_DIAL : -1;
        // Input events number keys as the config does.
        const flash = flashKey(m.serial, flashControl, ref.kind === 'key' ? ref.index : flashIndex);
        out.push({ id: moduleCtlId(m.serial, hw), ref, target, serial: m.serial, kind: m.kind, box, bounds: boundsPx(matrix, box), flash, rot: Math.round((Math.atan2(matrix[1], matrix[0]) * 180) / Math.PI) });
      };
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

  function resolve(serial: string, ref: ControlRef): { owner: Owner; cfg: Cfg | undefined } {
    const c = hub.config;
    const lane = lanes.get(serial);
    if (lane) return resolveLane(serial, lane, ref);
    const pageName = sharedPage;
    const owner = ownerOf(c, { ...ctx, page: pageName }, ref, live ? hub.state.reason : undefined);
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
  /** A module with its own controls: the page being edited if it is the picked one, else its first. */
  function resolveLane(serial: string, lane: Lane, ref: ControlRef): { owner: Owner; cfg: Cfg | undefined } {
    const page = serial === editor.module ? pageName : lane.module.page?.[0]?.name;
    const owner = ownerOf(hub.config, { ...ctx, page, lane }, ref, live ? hub.state.reason : undefined);
    const cfg = owner.kind === 'claim' ? undefined : controlIn(lane.module, ref, page);
    return { owner, cfg: cfg as Cfg | undefined };
  }
  const info = $derived(new Map(controls.map((c) => [c.id, resolve(c.serial, c.ref)])));

  /** The controls showing part of a merged key: which key it is, the one that stands for it, their part. */
  const merged = $derived.by(() => {
    const out = new Map<string, { group: string; ref: ControlRef; part: Part }>();
    const first = new Map<string, ControlRef & { kind: 'key' }>();
    for (const c of controls) {
      const { owner, cfg } = info.get(c.id)!;
      const k = cfg as KeyConfig | undefined;
      const cell = c.ref.kind === 'key' && k && isMerged(k) ? cellOf(k, c.ref.index) : undefined;
      if (c.ref.kind !== 'key' || !k || !cell) continue;
      const group = [c.serial, owner.kind, 'profile' in owner ? owner.profile : '', k.index].join('|');
      const lead = first.get(group);
      if (!lead || c.ref.index < lead.index) first.set(group, c.ref);
      // On the keypad as built, which may count its keys from the far corner.
      const [w, h] = spanOf(k);
      const at: [number, number] = c.ref.index === c.target ? cell : [w - 1 - cell[0], h - 1 - cell[1]];
      out.set(c.id, { group, ref: c.ref, part: { span: [w, h], turn: (((360 - c.rot) % 360) + 360) % 360, cell: at } });
    }
    for (const m of out.values()) m.ref = first.get(m.group)!;
    return out;
  });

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
    get lanes() { return lanes; },
    /** The picture of a key or the dial: the hub's own while live, a preview otherwise. */
    picture(c: Ctl): string | undefined {
      if (live) return hub.displays[displayKey(c.serial, c.target)];
      return previewOf(info.get(c.id)?.cfg, merged.get(c.id)?.part);
    },
    /** Degrees the picture is turned on screen: one key's preview is upright, the rest as on the hub. */
    pictureTurn: (c: Ctl) => (live || merged.has(c.id) ? 0 : c.rot),
    /** What selecting the control selects: a merged key's first shown key, else itself. */
    target: (c: Ctl): ControlRef => merged.get(c.id)?.ref ?? c.ref,
    /** The merged key it is part of, if any. */
    group: (c: Ctl) => merged.get(c.id)?.group,
    /** The control's marker (pinned, integration, inherited), if any. */
    marker(c: Ctl): { kind: MarkerKind; title: string } | undefined {
      if ((merged.get(c.id)?.ref ?? c.ref) !== c.ref) return undefined;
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
