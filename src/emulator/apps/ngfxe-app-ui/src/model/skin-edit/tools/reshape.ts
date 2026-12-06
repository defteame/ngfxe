// SPDX-License-Identifier: MPL-2.0
// Reshape (W), on `ngfxe.skin/5`: a drag on a selected shape's outline pulls the stretch under the
// pointer, the points and handle tips within the reach moved by the drag, less the farther along the outline they lie
// (a cosine falloff: `../ring-edit.ts`'s `reshape`). Each point keeps its kind. In mirror mode the partner's
// answering stretch is pulled the mirrored way (`./gestures.ts`).
//
// - Shift keeps the pull along the outline's normal at the spot grabbed.
// - `[` and `]` make the reach smaller or larger by a quarter (the session keeps it, `ToolCtx.reach`). A ring of the
//   reach's radius stands round the spot the pointer is over, and round the spot pulled while a drag runs.
// - The arrows pull the stretch last grabbed by a pixel (Shift 10, Alt 0.1); with none, they pan.
// - Each pull is one step ("reshape key 4"); Escape gives a drag up.

import { dist, len } from "../../geom";
import { outlineOf, sameShape, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { hitOf } from "../marks";
import { shortName } from "../partners";
import { cubicPoint, readRing, sideCubic, isCurveSide, drawnLine } from "../ring-edit";
import { ARROWS, nudgeGroup, panOf, pastSlop, reachOf, released, shapeWords } from "./common";
import { reshapeGesture } from "./gestures";
import { applyRing, mirrorFor, type Applied, type Mirror } from "./mirrored";
import type { PointerIn, Tool, ToolCtx, ToolOut } from "./tool";

/** The reach when the session sets none, picture pixels. */
export const DEFAULT_REACH = 20;

/** How much `[` and `]` change the reach by. */
export const REACH_STEP = 1.25;

/** A spot grabbed on an outline: its shape (and whether its cap's hole), the side leaving point `side` at `t`, and
 *  where it is. */
interface Spot {
  readonly shape: ShapeRef;
  readonly hole: boolean;
  readonly side: number;
  readonly t: number;
  readonly at: Pt;
}

/** Reshape's state: the spot last grabbed (for the arrows), and a press on it from `at` on the document `base`. */
export type ReshapeState =
  | { readonly kind: "idle"; readonly last?: Spot }
  | {
      readonly kind: "press";
      readonly spot: Spot;
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly base: SkinDoc;
      readonly dragging: boolean;
      readonly mirror: Mirror | null;
    };

const IDLE: ReshapeState = { kind: "idle" };

/** Reshape's words for the hint line. */
export const RESHAPE_WORDS = "Reshape: drag a selected outline to pull it · Shift: along its normal · [ ]: the reach";

/** The reach the session keeps, or the default. */
const reachIn = (ctx: ToolCtx) => (ctx.reach !== undefined && ctx.reach > 0 ? ctx.reach : DEFAULT_REACH);

/** The spot of the selected shapes' outlines a press at `p` takes, within `reach`. */
function spotAt(ctx: ToolCtx, p: Pt, reach: number): Spot | undefined {
  let best: { spot: Spot; d: number } | undefined;
  for (const shape of ctx.selection.shapes) {
    for (const hole of [false, true]) {
      const o = outlineOf(ctx.doc, shape, hole ? true : undefined);
      if (o?.kind !== "ring") continue;
      const hit = hitOf(o, [], p, reach);
      if (hit === undefined || hit.kind === "mark") continue;
      const d = dist(hit.at, p);
      // a rounded corner's arc pulled from its corner
      const spot: Spot =
        hit.kind === "side"
          ? { shape, hole, side: hit.side, t: hit.t, at: hit.at }
          : { shape, hole, side: hit.point, t: 0, at: hit.at };
      if (best === undefined || d < best.d) best = { spot, d };
    }
  }
  return best?.spot;
}

/** The outline's normal at a spot, a unit's length. */
function normalAt(doc: SkinDoc, s: Spot): Pt {
  const o = outlineOf(doc, s.shape, s.hole ? true : undefined);
  if (o?.kind !== "ring") return [0, 0];
  const points = readRing(o.ring);
  let tangent: Pt;
  if (isCurveSide(points, s.side)) {
    const c = sideCubic(points, s.side);
    const [a, b] = [cubicPoint(c, Math.max(0, s.t - 1e-4)), cubicPoint(c, Math.min(1, s.t + 1e-4))];
    tangent = [b[0] - a[0], b[1] - a[1]];
  } else {
    const [a, b] = drawnLine(points, s.side);
    tangent = [b[0] - a[0], b[1] - a[1]];
  }
  const l = len(tangent);
  return l === 0 ? [0, 0] : [-tangent[1] / l, tangent[0] / l];
}

/** A pull of `d` at the spot `s` on `base`, under the mirror `m`. */
function pull(base: SkinDoc, s: Spot, d: Pt, reach: number, m: Mirror | null): Applied | { readonly refused: string } {
  const o = outlineOf(base, s.shape, s.hole ? true : undefined);
  const n = o?.kind === "ring" ? o.ring.length : 0;
  return applyRing(base, s.shape, s.hole, reshapeGesture(s.side, s.t, d, reach, s.at, n), m);
}

/** A pull as the tool gives it back: its step named, or its refusal said; what mirror mode did besides (a partner
 *  written anew, a shape changed alone) said where `sayIt` (a drag's first move, a key). */
function pulled(
  state: ReshapeState,
  base: SkinDoc,
  s: Spot,
  done: Applied | { readonly refused: string },
  group: string,
  sayIt = true,
) {
  if ("refused" in done) return { state, said: done.refused, handled: true };
  const p = done.partner?.ref;
  const of =
    p === undefined || sameShape(p, s.shape)
      ? shapeWords(base, s.shape)
      : `${shortName(base, s.shape)} and ${shortName(base, p)}`;
  return {
    state,
    doc: done.doc,
    step: { label: `reshape ${of}`, group },
    ...(p === undefined || sameShape(p, s.shape) ? {} : { partners: [p] }),
    ghost: group === "drag" && done.ghosts.length > 0 ? done.ghosts : null,
    ...(sayIt && done.said !== undefined ? { said: done.said } : {}),
    handled: true,
  };
}

/** What the pointer is over with no press under way: the hint's words, the cursor, and the reach's ring round the spot
 *  a drag would pull. */
function hoverOf(e: PointerIn, ctx: ToolCtx): Pick<ToolOut<ReshapeState>, "hover" | "reachRing"> {
  const spot = spotAt(ctx, e.at, reachOf(e, ctx));
  const words =
    spot === undefined ? RESHAPE_WORDS : `Drag: pull the outline · reach ${String(Math.round(reachIn(ctx)))} px`;
  const reachRing = spot === undefined ? null : { at: spot.at, r: reachIn(ctx) };
  return { hover: { target: null, cursor: spot === undefined ? "default" : "grab", words }, reachRing };
}

export const reshapeTool: Tool<ReshapeState> = {
  id: "reshape",
  words: RESHAPE_WORDS,
  start: () => IDLE,

  pointer(s, e, ctx): ToolOut<ReshapeState> {
    if (e.type === "cancel")
      return s.kind === "press" && s.dragging ? { state: IDLE, discard: true, ghost: null } : { state: IDLE };
    if (e.type === "down") {
      const spot = spotAt(ctx, e.at, reachOf(e, ctx));
      if (spot === undefined) return { state: s, said: "Select a shape, then drag its outline" };
      const state: ReshapeState = {
        kind: "press",
        spot,
        at: e.at,
        pointer: e.pointer,
        base: ctx.doc,
        dragging: false,
        mirror: mirrorFor(ctx),
      };
      return { state, hover: null, cursor: "grabbing", reachRing: { at: spot.at, r: reachIn(ctx) } };
    }
    if (s.kind !== "press") return e.type === "move" ? { state: s, ...hoverOf(e, ctx) } : { state: s };
    // let go: what the pointer is over now, its cursor and ring (never the drag's grabbing hand left behind)
    if (released(e))
      return s.dragging
        ? { state: { kind: "idle", last: s.spot }, close: true, ghost: null, ...hoverOf(e, ctx) }
        : { state: { kind: "idle", last: s.spot }, ...hoverOf(e, ctx) };
    if (e.type !== "move") return { state: s };
    if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
    let d: Pt = [e.at[0] - s.at[0], e.at[1] - s.at[1]];
    if (e.shift) {
      const nrm = normalAt(s.base, s.spot);
      const k = d[0] * nrm[0] + d[1] * nrm[1];
      d = [nrm[0] * k, nrm[1] * k];
    }
    const next: ReshapeState = { ...s, dragging: true };
    const done = pulled(next, s.base, s.spot, pull(s.base, s.spot, d, reachIn(ctx), s.mirror), "drag", !s.dragging);
    return { ...done, reachRing: { at: [s.spot.at[0] + d[0], s.spot.at[1] + d[1]], r: reachIn(ctx) } };
  },

  key(s, e, ctx): ToolOut<ReshapeState> {
    // an arrow let go: the run of pulls it made is over, said
    if (e.type === "up") return ARROWS[e.key] === undefined ? { state: s } : { state: s, close: true, handled: true };
    if (e.key === "Escape" && s.kind === "press")
      return { state: IDLE, ...(s.dragging ? { discard: true } : {}), ghost: null, handled: true };
    if (e.key === "[" || e.key === "]") {
      const reach = e.key === "]" ? reachIn(ctx) * REACH_STEP : reachIn(ctx) / REACH_STEP;
      return { state: s, reach, said: `Reach ${String(Math.round(reach))} px`, handled: true };
    }
    const arrow = ARROWS[e.key];
    if (arrow === undefined) return { state: s };
    const last = s.kind === "idle" ? s.last : s.spot;
    if (last === undefined || outlineOf(ctx.doc, last.shape, last.hole ? true : undefined) === undefined)
      return { state: s, pan: panOf(arrow, e.shift), handled: true };
    const k = e.shift ? 10 : e.alt ? 0.1 : 1;
    const done = pull(ctx.doc, last, [arrow[0] * k, arrow[1] * k], reachIn(ctx), mirrorFor(ctx));
    return pulled(s, ctx.doc, last, done, nudgeGroup(ctx.selection), !e.repeat);
  },
};
