// SPDX-License-Identifier: MPL-2.0
// What the editor shows of a view of the document (`model/skin-edit/document.ts`): its shapes as the canvas draws them,
// each on its layer (the editing model's layers, `model/skin-edit/pick.ts`): the frame and the cutout's holes, the
// screens, the keys (each cap under its keys), the lights and the moves, with each one's words and SVG path data (a
// ring's drawing, `model/skin/ring.ts`; a box's four sides); a look's and a view's words; the size of a view's picture.
// Read-only: editing is the document's own operations.

import type { Skin5Look, Skin5Package, Skin5PictureLook, Skin5View } from "@ngfxe/core";

import {
  outlineOf,
  shapesOf as refsOf,
  viewAt,
  type Outline,
  type Pt,
  type Ring,
  type ShapeKind,
  type ShapeRef,
  type NewPicture,
  type SkinDoc,
  type ViewRef,
} from "../../model/skin-edit/document";
import { dist } from "../../model/geom";
import { MEDIA_TYPES, viewName } from "../../model/skin-edit/pictures";
import type { Size } from "./pictureSizes";
import { layerOf, LAYERS, type Layer } from "../../model/skin-edit/pick";
import { milli, pieces, ringD, type Xy } from "../../model/skin/ring";

export { layerOf, LAYERS, type Layer };

/** A layer's name in the canvas's corner. */
export const LAYER_WORDS: Readonly<Record<Layer, string>> = {
  frame: "Frame",
  screens: "Screens",
  keys: "Keys",
  caps: "Caps",
  lights: "Lights",
  moves: "Moves",
};

/** The order the kinds are drawn in, bottom first: a cap under the keys it carries. */
const DRAWN: readonly ShapeKind[] = ["frame", "hole", "screen", "cap", "key", "light", "move"];

/** A shape as the canvas draws it: what it is, its layer, its words, its outline (a cap's hole too) and its path
 *  data. */
export interface Drawn {
  ref: ShapeRef;
  layer: Layer;
  words: string;
  outline: Outline;
  d: string;
  hole?: Outline;
  holeD?: string;
}

/** A shape's reference within its view as one word (`key:5`): a DOM attribute's, a list's key. */
export function refId(r: Pick<ShapeRef, "kind" | "index">): string {
  return `${r.kind}:${String(r.index)}`;
}

/** A shape's words (`key 5`, `screen main`, `light keypad`), from its view. */
export function wordsOf(v: Skin5View, r: Pick<ShapeRef, "kind" | "index">): string {
  switch (r.kind) {
    case "frame":
      return "the frame";
    case "screen":
      return `screen ${v.screens?.[r.index]?.display ?? ""}`;
    case "key":
      return `key ${v.keys?.[r.index]?.key ?? ""}`;
    case "cap":
      return `the cap of ${(v.caps?.[r.index]?.keys ?? []).join(", ")}`;
    case "light":
      return `light ${v.lights?.[r.index]?.light ?? ""}`;
    case "move":
      return `move to ${v.moves?.[r.index]?.to ?? ""}`;
    case "hole":
      return `hole ${String(r.index + 1)} of the cutout`;
  }
}

/** An outline as SVG's path data: a ring's drawing (`M L C Z`, the crate's own numbers), a box's four sides. */
export function pathData(o: Outline): string {
  if (o.kind === "ring") return ringD(o.ring);
  const [x, y, w, h] = o.box;
  return `M ${String(x)} ${String(y)} H ${String(x + w)} V ${String(y + h)} H ${String(x)} Z`;
}

/** A ring being drawn, as path data: its sides from the first point to the last, the closing side left out (no
 *  corner rounded at an open end). */
export function drawingData(ring: Ring): string {
  const n = ring.length;
  const at = (i: number): Xy => {
    const p = ring[i];
    if (p === undefined) return [0, 0];
    const q: Pt = Array.isArray(p) ? [p[0], p[1]] : (p as { readonly at: Pt }).at;
    return [q[0], q[1]];
  };
  const text = (p: Xy) => `${milli(p[0])} ${milli(p[1])}`;
  let out = `M ${text(at(0))}`;
  let now = at(0);
  const to = (p: Xy, piece: string) => {
    if (dist(p, now) > 1e-9) out += ` L ${text(p)}`;
    out += piece;
  };
  for (const piece of pieces(ring)) {
    if (piece.kind === "corner") {
      if (piece.point === 0 || piece.point === n - 1) continue;
      to(piece.p[0], ` C ${text(piece.p[1])} ${text(piece.p[2])} ${text(piece.p[3])}`);
      now = piece.p[3];
    } else if (piece.side === n - 1) {
      continue;
    } else if (piece.kind === "line") {
      const b = piece.side === n - 2 ? at(n - 1) : piece.b;
      to(piece.side === 0 ? at(0) : piece.a, ` L ${text(b)}`);
      now = b;
    } else {
      to(piece.p[0], ` C ${text(piece.p[1])} ${text(piece.p[2])} ${text(piece.p[3])}`);
      now = piece.p[3];
    }
  }
  return out;
}

/** A ring's path data, kept by the ring (a document is immutable: a ring unchanged is the same list). */
const ringPaths = new WeakMap<object, string>();

/** An outline's path data, a ring's kept by the ring. */
function keptPath(o: Outline): string {
  if (o.kind !== "ring") return pathData(o);
  const kept = ringPaths.get(o.ring);
  if (kept !== undefined) return kept;
  const d = pathData(o);
  ringPaths.set(o.ring, d);
  return d;
}

/** The shapes of the view `ref` as the canvas draws them, bottom first. */
export function drawnShapes(doc: SkinDoc, ref: ViewRef): Drawn[] {
  const v = viewAt(doc, ref);
  if (v === undefined) return [];
  const out: Drawn[] = [];
  for (const r of refsOf(doc, ref)) {
    const outline = outlineOf(doc, r);
    if (outline === undefined) continue;
    const hole = r.kind === "cap" ? outlineOf(doc, r, true) : undefined;
    out.push({
      ref: r,
      layer: layerOf(r.kind),
      words: wordsOf(v, r),
      outline,
      d: keptPath(outline),
      ...(hole === undefined ? {} : { hole, holeD: keptPath(hole) }),
    });
  }
  return out
    .map((d, i) => ({ d, i }))
    .sort((a, b) => DRAWN.indexOf(a.d.ref.kind) - DRAWN.indexOf(b.d.ref.kind) || a.i - b.i)
    .map(({ d }) => d);
}

/** Whether a look is one of pictures (its views each a picture), not a generic look's colours or a model. */
export function isPictureLook(l: Skin5Look | undefined): l is Skin5PictureLook {
  return l?.kind === "picture";
}

/** The views of look `look` of a package (none for a look of no pictures: a generic look, a model). */
export function viewsOf(m: Skin5Package, look: number): readonly Skin5View[] {
  const l = m.looks[look];
  return isPictureLook(l) ? l.views : [];
}

/** A look's name: its title. */
export function lookWords(l: Skin5Look): string {
  return l.title;
}

/** A view's word on its tab: its side's, its poses first on a phone of several (`Open · Front`). */
export function viewWords(v: Skin5View): string {
  return viewName(v);
}

/** The size of a view's picture in its own pixels: a new picture's as read, else as loaded (`./pictureSizes.ts`); a
 *  picture that never loaded falls back to the frame's far corner. */
export function pictureSize(doc: SkinDoc, v: Skin5View, sizes: Readonly<Record<string, Size>> = {}): [number, number] {
  const added = doc.pictures.get(v.picture.file);
  if (added !== undefined) return [added.size[0], added.size[1]];
  // a copy of a package file: the size its file loaded at
  const loaded = sizes[doc.copies.get(v.picture.file) ?? v.picture.file];
  if (loaded !== undefined) return [loaded[0], loaded[1]];
  const [x, y, w, h] = v.frame;
  return [x + w, y + h];
}

/** The object URLs of the new pictures, one a picture's bytes. */
const fresh = new WeakMap<NewPicture, string>();

/** The new pictures' object URLs revoked (`pictures`: those of an editor closed); made again where one is shown. */
export function releaseNewPictures(pictures: Iterable<NewPicture>): void {
  for (const p of pictures) {
    const url = fresh.get(p);
    if (url === undefined) continue;
    URL.revokeObjectURL(url);
    fresh.delete(p);
  }
}

/** Where a view's picture `file` loads from: a new picture's bytes (an object URL, made once per picture), a copy's
 *  skin file, else the skin file (`pictures`, the session's). */
export function pictureUrl(doc: SkinDoc, pictures: Readonly<Record<string, string>>, file: string): string | undefined {
  const added = doc.pictures.get(file);
  if (added !== undefined) {
    const kept = fresh.get(added);
    if (kept !== undefined || typeof URL.createObjectURL !== "function") return kept;
    const url = URL.createObjectURL(new Blob([added.bytes as BlobPart], { type: MEDIA_TYPES[added.format] }));
    fresh.set(added, url);
    return url;
  }
  return pictures[doc.copies.get(file) ?? file];
}
