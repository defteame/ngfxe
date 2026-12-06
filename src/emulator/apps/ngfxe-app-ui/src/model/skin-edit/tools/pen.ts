// SPDX-License-Identifier: MPL-2.0
// The Pen (P): draws the outline of the row being placed point by point, as a curvature pen does. A click places a
// corner, a press-and-drag a smooth point (its handles from the smooth rule while drawing, `../ring-edit.ts`'s
// `penRing`). A press-drag near a placed point moves it; a double-click on it toggles corner and smooth; a double-click
// elsewhere closes. Closing (a click on the first point, Enter or that double-click) places the outline in one step,
// selected, and the chain goes on. Backspace or Ctrl+Z removes the last point while drawing; Escape discards the
// outline (asking once from three points). In mirror mode a key's unplaced partner is drawn as a ghost and placed at
// the close; an outline started and ended on the axis is half of a symmetric shape. The tool's state is plain JSON,
// kept in the draft.

import { axisMirror, axisRectified, type Axis } from "../axis";
import {
  placedShape,
  shapesOf,
  type Outline,
  type Pt,
  type ShapeRef,
  type ShapeTarget,
  type SkinDoc,
} from "../document";
import { mirrorImage } from "../mirror-map";
import { penRing, writeRing, type PenPoint } from "../ring-edit";
import { dist } from "../geom";
import { shortName } from "../partners";
import { pastSlop, reachOf, released, shapeWords, snapFor } from "./common";
import { drawAxis, NOTHING_TO_DRAW, withPartner } from "./draw";
import type { Ghost, Guide, PointerIn, Preview, Tool, ToolCtx, ToolOut } from "./tool";

/** A press while drawing: a new point (smooth once dragged past the slop), or a placed point moved. */
type PenPress =
  | {
      readonly kind: "new";
      readonly at: Pt;
      readonly to: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly dragging: boolean;
    }
  | {
      readonly kind: "edit";
      readonly i: number;
      readonly at: Pt;
      readonly from: Pt;
      readonly to: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly dragging: boolean;
    };

/** The Pen's state: no outline, or the points placed, those removed (for Ctrl/Cmd+Shift+Z), whether Escape was
 *  pressed once, and the press under way. */
export type PenState =
  | { readonly kind: "idle" }
  | {
      readonly kind: "drawing";
      readonly points: readonly PenPoint[];
      readonly undone: readonly PenPoint[];
      readonly escaped: boolean;
      readonly press: PenPress | null;
      /** Whether the last click placed the last point: a double-click's second press, coming down on it, closes. */
      readonly justPlaced: boolean;
    };

const IDLE: PenState = { kind: "idle" };

/** The Pen's words for the hint line. */
export const PEN_WORDS = "Pen · click: a corner · drag: a smooth point · click the first point or Enter: close";

/** The hint over the first point once a click there closes. */
export const CLOSE_WORDS = "Click: close the outline";

/** How near a placed point a press-drag must start to move it, screen pixels. */
export const EDIT_PX = 8;

/** How much of the way from the last point to the first the first point's reach may take, so a thin outline does not
 *  close early. */
const CLOSE_SHARE = 0.4;

/** How near the axis a point is on it, picture pixels. */
const ON_AXIS_PX = 1;

/** What the Pen draws: what is being placed, but a screen (the box draws a screen). */
const targetOf = (ctx: ToolCtx): ShapeTarget | undefined =>
  ctx.target === undefined || ctx.target.kind === "screen" ? undefined : ctx.target;

/** The placed point a press at `p` takes to move or turn: the nearest within [`EDIT_PX`] screen px. */
function placedAt(points: readonly PenPoint[], p: Pt, zoom: number): number | undefined {
  let best: { i: number; d: number } | undefined;
  points.forEach((q, i) => {
    const d = dist(q.at, p) * zoom;
    if (d <= EDIT_PX && (best === undefined || d < best.d)) best = { i, d };
  });
  return best?.i;
}

/** Whether a click at `p` closes: three points or more, `p` within the first point's reach (capped at
 *  [`CLOSE_SHARE`]). */
function closesAt(points: readonly PenPoint[], p: Pt, e: PointerIn, ctx: ToolCtx): boolean {
  const first = points[0];
  const last = points.at(-1);
  if (first === undefined || last === undefined || points.length < 3) return false;
  const reach = Math.min(reachOf(e, ctx), CLOSE_SHARE * dist(last.at, first.at));
  return dist(first.at, p) <= reach;
}

/** A point snapped while drawing: to this outline's own points and to the axis only. */
function snappedAt(p: Pt, e: PointerIn, ctx: ToolCtx, points: readonly PenPoint[]) {
  if (!ctx.snapping.shapes && !ctx.snapping.centre) return { at: p, guides: [] as readonly Guide[] };
  const own = { points: points.map((q) => q.at) };
  const only = { ...ctx, snapping: { ...ctx.snapping, shapes: true } };
  return snapFor(p, e, only, shapesOf(ctx.doc, ctx.view), ctx.doc, own);
}

/** Whether a point lies on the axis. */
const onAxis = (axis: Axis, p: Pt) => Math.abs(axisRectified(axis, p)[0]) <= ON_AXIS_PX;

/** One half drawn from the axis back to it, completed by its mirror image (the ends kept once); unchanged where its
 *  ends are not both on the axis. */
export function mirroredHalf(points: readonly PenPoint[], axis: Axis): readonly PenPoint[] {
  const first = points[0];
  const last = points.at(-1);
  if (
    first === undefined ||
    last === undefined ||
    points.length < 2 ||
    !onAxis(axis, first.at) ||
    !onAxis(axis, last.at)
  )
    return points;
  const back = points
    .slice(1, -1)
    .reverse()
    .map((p) => ({ at: axisMirror(axis, p.at), smooth: p.smooth }));
  return [...points, ...back];
}

/** The points placed, with repeats in a row (to the hundredth) dropped, the last against the first too. */
function distinct(points: readonly PenPoint[]): PenPoint[] {
  const same = (a: Pt, b: Pt) =>
    Math.round(a[0] * 100) === Math.round(b[0] * 100) && Math.round(a[1] * 100) === Math.round(b[1] * 100);
  const out: PenPoint[] = [];
  for (const p of points) {
    const last = out.at(-1);
    if (last === undefined || !same(last.at, p.at)) out.push(p);
  }
  while (out.length > 1) {
    const [a] = out;
    const z = out.at(-1);
    if (a === undefined || z === undefined || !same(a.at, z.at)) break;
    out.pop();
  }
  return out;
}

/** The outline the points draw, as a ring. */
const ringOutline = (points: readonly PenPoint[], r: number): Outline => ({
  kind: "ring",
  ring: writeRing(penRing(points, r).points),
});

/** The points with the press under way: a new point where it is (smooth once dragged), or a placed point moved. */
function withPress(points: readonly PenPoint[], press: PenPress | null): readonly PenPoint[] {
  if (press === null) return points;
  if (press.kind === "new") return [...points, { at: press.to, smooth: press.dragging }];
  return points.map((p, i) => (i === press.i ? { ...p, at: press.to } : p));
}

/** What is drawn while drawing: the open outline with its band to `pointer`, and in mirror mode the partner or other
 *  half as a ghost. */
function drawn(
  points: readonly PenPoint[],
  pointer: Pt | undefined,
  ctx: ToolCtx,
  close?: Pt,
): Pick<ToolOut<PenState>, "preview" | "ghost"> {
  if (points.length === 0) return { preview: null, ghost: null };
  const r = ctx.radius ?? 0;
  const preview: Preview = {
    outline: ringOutline(points, r),
    drawing: true,
    ...(pointer === undefined ? {} : { open: pointer }),
    ...(close === undefined ? {} : { close }),
  };
  return { preview, ghost: ghostOf(points, ctx, r) };
}

function ghostOf(points: readonly PenPoint[], ctx: ToolCtx, r: number): readonly Ghost[] | null {
  const target = targetOf(ctx);
  if (!ctx.mirror || target === undefined || points.length < 2) return null;
  const axis = drawAxis(ctx);
  const half = mirroredHalf(points, axis);
  if (half !== points) return [{ outline: ringOutline(half, r) }];
  const own = ringOutline(points, r);
  if (target.kind !== "key" || own.kind !== "ring") return null;
  const done = withPartner(ctx.doc, target, own, ctx);
  if (done.partner === undefined) return null;
  return [{ outline: { kind: "ring", ring: writeRing(mirrorImage(penRing(points, r).points, axis)) } }];
}

/** The outline closed and placed; nothing where fewer than three distinct points are placed. */
function close(points: readonly PenPoint[], ctx: ToolCtx): ToolOut<PenState> {
  const target = targetOf(ctx);
  const kept = distinct(points);
  if (target === undefined || kept.length < 3)
    return { state: IDLE, preview: null, ghost: null, guides: [], said: "An outline needs 3 points at least" };
  const half = ctx.mirror ? mirroredHalf(kept, drawAxis(ctx)) : kept;
  const outline = ringOutline(distinct(half), ctx.radius ?? 0);
  const placed = placedShape(ctx.doc, ctx.view, target, outline);
  const both: { readonly doc: SkinDoc; readonly partner?: ShapeRef } =
    half === kept ? withPartner(placed.doc, target, outline, ctx) : { doc: placed.doc };
  const label =
    both.partner === undefined
      ? `draw ${shapeWords(placed.doc, placed.ref)}`
      : `draw ${shortName(both.doc, placed.ref)} and ${shortName(both.doc, both.partner)}`;
  return {
    state: IDLE,
    doc: both.doc,
    step: { label },
    selection: { shapes: [placed.ref], nodes: [] },
    placed: placed.ref,
    preview: null,
    ghost: null,
    guides: [],
  };
}

export const penTool: Tool<PenState> = {
  id: "pen",
  words: PEN_WORDS,
  start: () => IDLE,

  pointer(s, e, ctx): ToolOut<PenState> {
    if (targetOf(ctx) === undefined) {
      const hover = { target: null, cursor: "not-allowed", words: NOTHING_TO_DRAW };
      return { state: s, cursor: "not-allowed", ...(e.type === "move" ? { hover } : {}) };
    }
    const points = s.kind === "drawing" ? s.points : [];
    if (e.type === "cancel") {
      // a cancelled press leaves no point; those placed stay
      return s.kind === "drawing" ? { state: { ...s, press: null }, ...drawn(points, undefined, ctx) } : { state: s };
    }
    const snapped = snappedAt(e.at, e, ctx, points);
    if (e.type === "down") {
      // the second press of a double-click that has just closed the outline starts none
      if (s.kind === "idle" && e.clicks >= 2) return { state: s, handled: true };
      const i = placedAt(points, e.at, ctx.zoom);
      if (s.kind === "drawing" && e.clicks >= 2) {
        // a double-click: its first click placed the last point, so it closes; on an earlier point it toggles the point
        const onJustPlaced = s.justPlaced && i === points.length - 1;
        if (i !== undefined && !onJustPlaced) {
          const turned = points.map((p, k) => (k === i ? { ...p, smooth: !p.smooth } : p));
          return {
            state: { ...s, points: turned, press: null, justPlaced: false },
            ...drawn(turned, undefined, ctx),
            handled: true,
          };
        }
        return close(points, ctx);
      }
      if (s.kind === "drawing" && closesAt(points, e.at, e, ctx)) return close(points, ctx);
      const base = s.kind === "drawing" ? s : { points: [], undone: [], escaped: false };
      const press: PenPress =
        i !== undefined && s.kind === "drawing"
          ? {
              kind: "edit",
              i,
              at: e.at,
              from: points[i]?.at ?? e.at,
              to: points[i]?.at ?? e.at,
              pointer: e.pointer,
              dragging: false,
            }
          : { kind: "new", at: snapped.at, to: snapped.at, pointer: e.pointer, dragging: false };
      const state: PenState = {
        kind: "drawing",
        points: base.points,
        undone: [],
        escaped: false,
        press,
        justPlaced: false,
      };
      return {
        state,
        ...drawn(withPress(base.points, press), undefined, ctx),
        guides: snapped.guides,
        hover: null,
        cursor: "crosshair",
      };
    }
    if (s.kind !== "drawing") {
      const hover = { target: null, cursor: "crosshair", words: PEN_WORDS };
      return { state: s, guides: snapped.guides, cursor: "crosshair", ...(e.type === "move" ? { hover } : {}) };
    }
    const press = s.press;
    if (press === null) {
      if (e.type !== "move") return { state: s };
      // the band to the pointer; over the first point, a click closes; over a placed point, a drag moves it
      const first = points[0];
      if (first !== undefined && closesAt(points, e.at, e, ctx)) {
        const hover = { target: { kind: "close" as const, at: first.at }, cursor: "crosshair", words: CLOSE_WORDS };
        return { state: s, hover, ...drawn(points, first.at, ctx, first.at), guides: [] };
      }
      const i = placedAt(points, e.at, ctx.zoom);
      const over = i === undefined ? undefined : points[i];
      const hover =
        i === undefined || over === undefined
          ? { target: null, cursor: "crosshair", words: PEN_WORDS }
          : {
              target: { kind: "drawn" as const, i, at: over.at },
              cursor: "crosshair",
              words: `Drag: move point ${String(i + 1)} · double-click: ${over.smooth ? "corner" : "smooth"}`,
            };
      return { state: s, hover, ...drawn(points, snapped.at, ctx), guides: snapped.guides };
    }
    if (released(e)) {
      if (press.kind === "new") {
        // within the slop: a corner where the press came down; else a smooth point where it was released
        const p: PenPoint = press.dragging ? { at: press.to, smooth: true } : { at: press.at, smooth: false };
        const next = [...points, p];
        return {
          state: { ...s, points: next, press: null, escaped: false, justPlaced: true },
          ...drawn(next, undefined, ctx),
          guides: [],
        };
      }
      const next = withPress(points, press);
      return { state: { ...s, points: next, press: null }, ...drawn(next, undefined, ctx), guides: [] };
    }
    if (e.type !== "move") return { state: s };
    const dragging = press.dragging || pastSlop(press, e.at, ctx.zoom);
    if (!dragging) return { state: s };
    const others = press.kind === "edit" ? points.filter((_, k) => k !== press.i) : points;
    const to = snappedAt(e.at, e, ctx, others);
    const next: PenPress = { ...press, to: to.at, dragging: true };
    return { state: { ...s, press: next }, ...drawn(withPress(points, next), undefined, ctx), guides: to.guides };
  },

  key(s, e, ctx): ToolOut<PenState> {
    if (e.type !== "down" || s.kind !== "drawing") return { state: s };
    const points = s.points;
    if (e.key === "Enter") return { ...close(points, ctx), handled: true };
    if (e.key === "Escape") {
      if (points.length >= 3 && !s.escaped)
        return {
          state: { ...s, escaped: true },
          said: `Escape again discards ${String(points.length)} points · Enter: close`,
          handled: true,
        };
      return { state: IDLE, preview: null, ghost: null, guides: [], handled: true };
    }
    const z = e.code === "KeyZ" || e.key.toLowerCase() === "z";
    const redo = e.mod && ((z && e.shift) || e.code === "KeyY" || e.key.toLowerCase() === "y");
    if (redo) {
      const back = s.undone.at(-1);
      if (back === undefined) return { state: s, handled: true };
      const next = [...points, back];
      return {
        state: { ...s, points: next, undone: s.undone.slice(0, -1), justPlaced: false },
        ...drawn(next, undefined, ctx),
        handled: true,
      };
    }
    if (e.key === "Backspace" || (e.mod && z)) {
      const last = points.at(-1);
      // no point placed: the editor's own undo
      if (last === undefined) return { state: IDLE, preview: null, ghost: null };
      const next = points.slice(0, -1);
      const state: PenState =
        next.length === 0 ? IDLE : { ...s, points: next, undone: [...s.undone, last], press: null, justPlaced: false };
      return { state, ...drawn(next, undefined, ctx), handled: true };
    }
    return { state: s };
  },
};
