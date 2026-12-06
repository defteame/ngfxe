// SPDX-License-Identifier: MPL-2.0
// Turning and scaling the selected shapes: the select tool's handles round the selection, and what each drag writes.
//
// - **The handles** (`transformHandlesOf`): the selection's four corners and four side middles (`nw`, `n`, `ne`, `e`,
//   `se`, `s`, `sw`, `w`), and a turn knob (`turn`) 24 screen px above the top side's middle. The canvas draws each as
//   `[data-transform="<id>"]`.
// - **A corner** scales the selection about the opposite corner (Alt: about its middle; Shift keeps its proportions).
//   **A side's middle** scales across that side alone. **The knob** turns it about its middle (Shift: 15° steps).
// - **What it writes** (`../ring-edit.ts`): each ring's points scaled or turned with their handles; a uniform scale
//   scales the radii, any other first writes rounded corners as their tangent points; a box (a screen) scales in whole
//   pixels and never turns (its picture turns by Turned, in the properties). The frame does neither.
// - **In mirror mode** each partner takes the mirrored transform: the same factors about the mirror of the origin,
//   turned the other way about the mirror of the middle.

import { axisMirror, type Axis } from "../axis";
import { outlineOf, sameShape, withOutline, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { extentOf, type Extent } from "../geom";
import { readRing, scaleRing, turnRing, writeRing } from "../ring-edit";
import { partnerTake, type Mirror } from "./mirrored";

/** A handle round the selection. */
export type TransformId = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w" | "turn";

/** How far the turn knob stands above the selection's top side, screen pixels. */
export const TURN_KNOB_PX = 24;

/** The shapes a transform takes: those selected but the frame. */
const transformable = (shapes: readonly ShapeRef[]) => shapes.filter((s) => s.kind !== "frame");

/** The extent of the shapes `shapes`' outlines together. */
export function extentOfShapes(doc: SkinDoc, shapes: readonly ShapeRef[]): Extent | undefined {
  let e: Extent | undefined;
  for (const s of transformable(shapes)) {
    const o = outlineOf(doc, s);
    if (o === undefined) continue;
    const x = extentOf(o);
    e = e === undefined ? x : [Math.min(e[0], x[0]), Math.min(e[1], x[1]), Math.max(e[2], x[2]), Math.max(e[3], x[3])];
  }
  return e;
}

/** The handles round the selection at `zoom`; none with nothing to transform. */
export function transformHandlesOf(
  doc: SkinDoc,
  shapes: readonly ShapeRef[],
  zoom: number,
): { readonly id: TransformId; readonly at: Pt }[] {
  const e = extentOfShapes(doc, shapes);
  if (e === undefined || e[2] - e[0] <= 0 || e[3] - e[1] <= 0) return [];
  const [x0, y0, x1, y1] = e;
  const [mx, my] = [(x0 + x1) / 2, (y0 + y1) / 2];
  return [
    { id: "nw", at: [x0, y0] },
    { id: "n", at: [mx, y0] },
    { id: "ne", at: [x1, y0] },
    { id: "e", at: [x1, my] },
    { id: "se", at: [x1, y1] },
    { id: "s", at: [mx, y1] },
    { id: "sw", at: [x0, y1] },
    { id: "w", at: [x0, my] },
    { id: "turn", at: [mx, y0 - TURN_KNOB_PX / Math.max(zoom, 1e-6)] },
  ];
}

/** A transform of the selection: a scale by `sx` across and `sy` down about `origin`, or a turn by `angle` radians
 *  about `centre`. */
export type Transform =
  | { readonly kind: "scale"; readonly origin: Pt; readonly sx: number; readonly sy: number }
  | { readonly kind: "turn"; readonly centre: Pt; readonly angle: number };

/** The transform a handle's drag gives: the handle `id` pressed at `from` on the extent `e`, the pointer
 *  now at `to`; Shift and Alt as the module head says. */
export function transformOf(id: TransformId, e: Extent, from: Pt, to: Pt, shift: boolean, alt: boolean): Transform {
  const [x0, y0, x1, y1] = e;
  const middle: Pt = [(x0 + x1) / 2, (y0 + y1) / 2];
  if (id === "turn") {
    let angle = Math.atan2(to[1] - middle[1], to[0] - middle[0]) - Math.atan2(from[1] - middle[1], from[0] - middle[0]);
    if (shift) angle = Math.round(angle / (Math.PI / 12)) * (Math.PI / 12);
    return { kind: "turn", centre: middle, angle };
  }
  const xs = id.includes("w") ? -1 : id.includes("e") ? 1 : 0;
  const ys = id.includes("n") ? -1 : id.includes("s") ? 1 : 0;
  const origin: Pt = alt ? middle : [xs < 0 ? x1 : xs > 0 ? x0 : middle[0], ys < 0 ? y1 : ys > 0 ? y0 : middle[1]];
  const span = (lo: number, hi: number) => Math.max(hi - lo, 1e-9);
  const d: Pt = [to[0] - from[0], to[1] - from[1]];
  const k = alt ? 2 : 1;
  let sx = xs === 0 ? 1 : 1 + (xs * d[0] * k) / span(x0, x1);
  let sy = ys === 0 ? 1 : 1 + (ys * d[1] * k) / span(y0, y1);
  if (shift) {
    // the proportions kept: the larger of the two changes, or the one dragged on a side
    const s = xs === 0 ? sy : ys === 0 ? sx : Math.abs(sx - 1) >= Math.abs(sy - 1) ? sx : sy;
    sx = s;
    sy = s;
  }
  return { kind: "scale", origin, sx, sy };
}

/** A transform as its mirror image takes it about the axis: the same factors about the origin's mirror, or the other
 *  way round about the middle's mirror. */
function mirroredTransform(t: Transform, axis: Axis): Transform {
  return t.kind === "scale"
    ? { ...t, origin: axisMirror(axis, t.origin) }
    : { kind: "turn", centre: axisMirror(axis, t.centre), angle: -t.angle };
}

/** One shape transformed on `doc` (a cap with its hole), or why not. */
function transformed(doc: SkinDoc, ref: ShapeRef, t: Transform): SkinDoc | string {
  let d = doc;
  for (const hole of ref.kind === "cap" ? [false, true] : [false]) {
    const o = outlineOf(d, ref, hole ? true : undefined);
    if (o === undefined) continue;
    const h = hole ? (true as const) : undefined;
    if (o.kind === "box") {
      if (t.kind === "turn") return "A screen's box can't turn: set Turned in its properties";
      const [x, y, w, bh] = o.box;
      const f = (p: Pt): Pt => [t.origin[0] + (p[0] - t.origin[0]) * t.sx, t.origin[1] + (p[1] - t.origin[1]) * t.sy];
      const a = f([x, y]);
      const b = f([x + w, y + bh]);
      const box = [
        Math.round(Math.min(a[0], b[0])),
        Math.round(Math.min(a[1], b[1])),
        Math.round(Math.abs(b[0] - a[0])),
        Math.round(Math.abs(b[1] - a[1])),
      ] as const;
      d = withOutline(d, ref, { kind: "box", box }, h);
      continue;
    }
    const points = readRing(o.ring);
    const next =
      t.kind === "scale" ? scaleRing(points, t.origin, t.sx, t.sy).points : turnRing(points, t.centre, t.angle);
    d = withOutline(d, ref, { kind: "ring", ring: writeRing(next) }, h);
  }
  return d;
}

/** The shapes `shapes` transformed by `t` on `base`, their partners under the mirror `m` by its mirror image (module
 *  head): the document, the partners transformed, and what was said where a shape could not be. */
export function transformBoth(
  base: SkinDoc,
  shapes: readonly ShapeRef[],
  t: Transform,
  m: Mirror | null,
): { readonly doc: SkinDoc; readonly partners: readonly ShapeRef[]; readonly said?: string } {
  let doc = base;
  let said: string | undefined;
  const partners: ShapeRef[] = [];
  const todo = transformable(shapes);
  for (const ref of todo) {
    const done = transformed(doc, ref, t);
    if (typeof done === "string") said = done;
    else doc = done;
    const take = partnerTake(m, base, ref);
    if (m === null || take === undefined || take.self) continue;
    if (todo.some((x) => sameShape(x, take.ref)) || partners.some((x) => sameShape(x, take.ref))) continue;
    const theirs = transformed(doc, take.ref, mirroredTransform(t, m.axis));
    if (typeof theirs === "string") said = theirs;
    else {
      doc = theirs;
      partners.push(take.ref);
    }
  }
  return said === undefined ? { doc, partners } : { doc, partners, said };
}
