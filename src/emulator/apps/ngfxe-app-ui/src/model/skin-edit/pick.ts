// SPDX-License-Identifier: MPL-2.0
// The pick: the shape a press at a point takes, also what the hover outlines and every tool works on. Shapes on hidden
// or locked layers are not taken (a press on a locked shape alone says so: `lockedAt`). A shape is taken where its
// outline holds the point or its edge passes within [`PICK_PX`] screen pixels (wider for a finger); a cap not through
// its hole. The smallest shape wins (a key before its cap); the frame only by its border, where nothing else is.
// `stackAt` gives every shape at a point, `pickBelow` the one below the selection (Alt+click).

import {
  outlineOf,
  sameShape,
  shapesOf,
  type Pt,
  type ShapeKind,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "./document";
import { distToOutline, extentOf, inOutline } from "./geom";

/** The canvas's layers, in the order they are listed (each shape is drawn in its kind's order: `drawnShapes`): a cap
 *  is a layer of its own, beside the keys it carries, so that it shows, hides and locks apart from them. */
export const LAYERS = ["frame", "screens", "keys", "caps", "lights", "moves"] as const;

/** A layer of the canvas. */
export type Layer = (typeof LAYERS)[number];

/** The layer a kind of shape is drawn on (a hole the cutout cuts: the frame's, with the picture's making). */
export function layerOf(kind: ShapeKind): Layer {
  switch (kind) {
    case "frame":
    case "hole":
      return "frame";
    case "screen":
      return "screens";
    case "key":
      return "keys";
    case "cap":
      return "caps";
    case "light":
      return "lights";
    case "move":
      return "moves";
  }
}

/** Which layers are shown, and which locked (shown, but neither taken nor snapped to). */
export interface LayerView {
  readonly shown: Readonly<Record<Layer, boolean>>;
  readonly locked: Readonly<Record<Layer, boolean>>;
}

/** How far from its edge a shape is taken, screen pixels: a mouse's and a pen's, and a finger's. */
export const PICK_PX = { mouse: 4, pen: 4, touch: 12 } as const;

/** What the pick needs to know. */
export interface PickCtx {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly layers: LayerView;
  /** Screen pixels a picture pixel. */
  readonly zoom: number;
  readonly pointer: keyof typeof PICK_PX;
}

/** The order the kinds are drawn in, bottom first (`../../features/skin-editor/shapes.ts`'s): of two shapes
 *  alike, the later is on top. */
const DRAWN: readonly ShapeKind[] = ["frame", "hole", "screen", "cap", "key", "light", "move"];

/** Whether a shape may be taken: its layer shown and not locked. */
export function takeable(layers: LayerView, kind: ShapeKind): boolean {
  const l = layerOf(kind);
  return layers.shown[l] && !layers.locked[l];
}

/** Every shape a press at `p` takes, the smallest first, the frame last. */
export function stackAt(ctx: PickCtx, p: Pt): ShapeRef[] {
  const reach = PICK_PX[ctx.pointer] / Math.max(ctx.zoom, 1e-6);
  const hits: { ref: ShapeRef; area: number; order: number }[] = [];
  let frame: ShapeRef | undefined;
  for (const [i, s] of shapesOf(ctx.doc, ctx.view).entries()) {
    if (!takeable(ctx.layers, s.kind)) continue;
    const o = outlineOf(ctx.doc, s);
    if (o === undefined) continue;
    const e = extentOf(o);
    // nothing to take: an outline of no size; a point further than the reach past its extent
    if (e[2] - e[0] <= 0 && e[3] - e[1] <= 0) continue;
    if (p[0] < e[0] - reach || p[0] > e[2] + reach || p[1] < e[1] - reach || p[1] > e[3] + reach) continue;
    if (s.kind === "frame") {
      if (distToOutline(o, p) <= reach) frame = s;
      continue;
    }
    const hole = s.kind === "cap" ? outlineOf(ctx.doc, s, true) : undefined;
    const inside = inOutline(o, p) && !(hole !== undefined && inOutline(hole, p));
    const near = distToOutline(o, p) <= reach || (hole !== undefined && distToOutline(hole, p) <= reach);
    if (!inside && !near) continue;
    hits.push({ ref: s, area: (e[2] - e[0]) * (e[3] - e[1]), order: DRAWN.indexOf(s.kind) * 10_000 + i });
  }
  hits.sort((a, b) => a.area - b.area || b.order - a.order);
  const out = hits.map((h) => h.ref);
  if (frame !== undefined) out.push(frame);
  return out;
}

/** No layer locked. */
export const NONE_LOCKED: Readonly<Record<Layer, boolean>> = Object.fromEntries(
  LAYERS.map((l) => [l, false]),
) as Record<Layer, boolean>;

/** The locked layer a press at `p` lands on where it takes nothing else: the topmost shape there of a layer shown but
 *  locked, the canvas leaving it alone; none where the press takes a shape, or lands on no locked one. */
export function lockedAt(ctx: PickCtx, p: Pt): Layer | undefined {
  if (stackAt(ctx, p).length > 0) return undefined;
  const open: PickCtx = { ...ctx, layers: { shown: ctx.layers.shown, locked: NONE_LOCKED } };
  const under = stackAt(open, p).find((s) => ctx.layers.locked[layerOf(s.kind)]);
  return under === undefined ? undefined : layerOf(under.kind);
}

/** What the canvas says of a press on a locked layer's shape: whose list is locked, and where to unlock it. */
export function lockedWords(layer: Layer): string {
  if (layer === "frame") return "The frame is locked: unlock it in Structure to edit it";
  return `${layer.charAt(0).toUpperCase()}${layer.slice(1)} are locked: unlock them in Structure to edit them`;
}

/** The shape a press at `p` takes, where there is one. */
export function pick(ctx: PickCtx, p: Pt): ShapeRef | undefined {
  return stackAt(ctx, p)[0];
}

/** The shape under `p` below the one of `current` the stack holds (after the last, the first again); the top one
 *  where the stack holds none of them. */
export function pickBelow(ctx: PickCtx, p: Pt, current: readonly ShapeRef[]): ShapeRef | undefined {
  const stack = stackAt(ctx, p);
  const at = stack.findIndex((s) => current.some((c) => sameShape(c, s)));
  return at < 0 ? stack[0] : stack[(at + 1) % stack.length];
}
