// Key and dial pictures for profiles that are not live: rendered from the config through the
// service's `preview_face` (the same renderer as on the hub, placeholder data for widgets) and
// cached by face. Live profiles show the hub's own pictures (`hub.displays`).

import { invoke } from './backend';
import type { Face } from './types';

/** The part of a merged key's picture on one of its keys, for the `preview_face` command. */
export interface Part {
  /** Columns and rows of the keypad as built. */
  span: [number, number];
  /** Degrees the picture is turned clockwise on the keypad. */
  turn: number;
  cell: [number, number];
}

/** `JSON({ face, …part })` → data URL. */
export const previews = $state<Record<string, string>>({});
const pending = new Set<string>();

/** Only the fields the renderer reads (a key's actions are not part of its picture). */
export function faceOf(f: Face | undefined): Face | undefined {
  if (!f) return undefined;
  const { label, image, background, text_color, outline_color, widget, fit, label_over_image } = f;
  const face: Face = { label, image, background, text_color, outline_color, widget, fit, label_over_image };
  for (const k of Object.keys(face) as (keyof Face)[]) if (face[k] === undefined || face[k] === '') delete face[k];
  return Object.keys(face).length ? face : undefined;
}

/**
 * The picture for a face: the cached one, or undefined while it renders (the first read starts
 * it; reading it again in a reactive context updates when it arrives).
 */
export function previewOf(f: Face | undefined, part?: Part): string | undefined {
  const face = faceOf(f);
  if (!face) return undefined;
  const args = { face, ...part };
  const key = JSON.stringify(args);
  const hit = previews[key];
  if (hit !== undefined || pending.has(key)) return hit || undefined;
  pending.add(key);
  invoke<string>('preview_face', args)
    .then((src) => (previews[key] = src))
    .catch(() => (previews[key] = ''))
    .finally(() => pending.delete(key));
  return undefined;
}
