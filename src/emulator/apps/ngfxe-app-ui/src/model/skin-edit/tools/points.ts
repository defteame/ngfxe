// SPDX-License-Identifier: MPL-2.0
// The points tool (A): the selected shapes' points, handles, radius dots, sides and fair curves' control points, taken
// by tiers (`../marks.ts`'s `hitOf`) and edited by `../ring-edit.ts`'s gestures, in mirror mode on the partner too
// (`./mirrored.ts`). Every gesture keeps the smooth points it touches in line (`inLineAgain`) and is one step, named as
// Undo's tooltip names it ("move a point of key 4"); the selection follows the points it renumbers. A locked list's
// shapes keep their marks but take no press.

import { outlineOf, sameShape, withoutShapes, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { dist, type Extent } from "../geom";
import {
  handleId,
  hitOf,
  marksOf,
  ON_MARK_PX,
  radiusDotAt,
  sameHandle,
  type Handle,
  type Hit,
  type Mark,
} from "../marks";
import { answerPoint } from "../mirror-map";
import { lockedWords, takeable, type Layer } from "../pick";
import { shortName } from "../partners";
import {
  bisectorOf,
  isNone,
  radiusCap,
  radiusPerPixel,
  readRing,
  roundable,
  type EditPoint,
  type Edited,
} from "../ring-edit";
import type { Held } from "../snap";
import {
  ARROWS,
  lockedUnder,
  lockedWay,
  NONE,
  panOf,
  pastSlop,
  reachOf,
  released,
  shapeAt,
  shapeWords,
  snapFor,
  snapHandleFor,
  nudgeGroup,
  radiusWords,
  stepShapesWords,
  stepWords,
  undoOffer,
  unroundWords,
} from "./common";
import { clipboardKey } from "./clipboard";
import {
  bendGesture,
  controlGesture,
  deleteGesture,
  movePointsGesture,
  moveHandleGesture,
  radiusGesture,
  splitCornerGesture,
  splitGesture,
  straightenGesture,
  toggleGesture,
} from "./gestures";
import { applyRing, mirrorFor, moveBoth, partnerTake, type Applied, type Mirror } from "./mirrored";
import type { Hover, KeyIn, NodeRef, PointerIn, Selection, Tool, ToolCtx, ToolOut } from "./tool";

interface Of {
  readonly shape: ShapeRef;
  readonly hole: boolean;
}

/** What a press took. */
type Took =
  | { readonly kind: "points"; readonly of: Of; readonly grabbed: number; readonly indices: readonly number[] }
  | { readonly kind: "handle"; readonly of: Of; readonly i: number; readonly which: "in" | "out"; readonly tip: Pt }
  | { readonly kind: "side"; readonly of: Of; readonly side: number; readonly t: number; readonly spot: Pt }
  | {
      readonly kind: "radius";
      readonly of: Of;
      readonly i: number;
      readonly r0: number;
      readonly k: number;
      readonly way: Pt;
    }
  | { readonly kind: "control"; readonly of: Of; readonly i: number; readonly at: Pt }
  | { readonly kind: "marquee"; readonly add: boolean; readonly take: boolean; readonly locked?: Layer };

/** The tool's state: idle, or a press on what it took (a drag once `dragging`) from `at` on `base`, with what a
 *  click selects, what the snap holds to, and the mirror decided at the press. */
export type PointsState =
  | {
      readonly kind: "idle";
      /** The side the pointer is over (Shift+L straightens it). */
      readonly side?: { readonly of: Of; readonly side: number };
      /** What the last press took: a double-click counts only on the same thing. */
      readonly tap?: string;
    }
  | {
      readonly kind: "press";
      readonly took: Took;
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly base: SkinDoc;
      readonly click: Selection;
      readonly dragging: boolean;
      readonly held: Held;
      readonly mirror: Mirror | null;
      readonly tap: string;
    };

const IDLE: PointsState = { kind: "idle" };

/** A side's cursor: a bent stroke with a dot, the press point at the dot. */
export const BEND_CURSOR =
  'url("data:image/svg+xml,' +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 20 20"><path d="M2 16 Q10 0 18 16" fill="none" stroke="white" stroke-width="4"/><path d="M2 16 Q10 0 18 16" fill="none" stroke="black" stroke-width="2"/><circle cx="10" cy="8" r="2.5" fill="black" stroke="white" stroke-width="1"/></svg>',
  ) +
  '") 10 8, crosshair';

/** What a press took, in words, for telling a double-click on the same thing from two presses on two. */
function tapOf(of: Of, hit: Hit): string {
  const at = `${of.shape.kind}:${String(of.shape.index)}:${of.hole ? "h" : ""}`;
  if (hit.kind === "mark") return `${at}:${handleId(hit.mark.handle)}`;
  return hit.kind === "side" ? `${at}:side:${String(hit.side)}` : `${at}:arc:${String(hit.point)}`;
}

/** The hint while a smooth point's handle is dragged: the kinds that part its handles. */
export const SMOOTH_HANDLE_WORDS =
  "Smooth: its handles stay in line · double-click: make it a corner · set Kind to Curve to move them apart";

/** What a radius dot dragged past what its sides allow says: the radius it stops at. */
export function capWords(cap: number): string {
  return `Radius ${radiusWords(cap)} (maximum)`;
}

export const POINTS_WORDS =
  "Points: drag a point, handle or side · double-click: toggle smooth, or add a point · Shift: add to selection · Enter: back to Select";

/** A mark's reference on an outline. */
const nodeOf = (of: Of, handle: Handle): NodeRef =>
  of.hole ? { shape: of.shape, handle, hole: true } : { shape: of.shape, handle };

/** Whether a node is on the outline `of`. */
const onOutline = (n: NodeRef, of: Of) => sameShape(n.shape, of.shape) && (n.hole === true) === of.hole;

const sameNode = (a: NodeRef, b: NodeRef) =>
  sameShape(a.shape, b.shape) && (a.hole === true) === (b.hole === true) && sameHandle(a.handle, b.handle);

function outlinesOf(ctx: ToolCtx, doc = ctx.doc): { readonly of: Of; readonly marks: readonly Mark[] }[] {
  const out: { of: Of; marks: readonly Mark[] }[] = [];
  for (const shape of ctx.selection.shapes) {
    for (const hole of [false, true]) {
      const o = outlineOf(doc, shape, hole ? true : undefined);
      if (o === undefined) continue;
      const of = { shape, hole };
      const selected = ctx.selection.nodes.filter((n) => onOutline(n, of)).map((n) => n.handle);
      out.push({ of, marks: marksOf(o, { zoom: ctx.zoom, selected, controls: true, finger: ctx.finger === true }) });
    }
  }
  return out;
}

/** What a press at `p` takes among the selected shapes' marks and sides, within `reach`. */
function hitAll(ctx: ToolCtx, p: Pt, reach: number): { readonly of: Of; readonly hit: Hit } | undefined {
  const tier = (h: Hit) =>
    h.kind === "mark"
      ? ["corner", "rounded", "smooth", "box"].includes(h.mark.glyph)
        ? 0
        : h.mark.glyph === "radius"
          ? 2
          : 1
      : 3;
  const far = (h: Hit) => (h.kind === "mark" ? dist(h.mark.at, p) : dist(h.at, p));
  let best: { of: Of; hit: Hit; tier: number; d: number } | undefined;
  for (const { of, marks } of outlinesOf(ctx)) {
    // a locked list's shape (selected from the structure): marks drawn, no press taken
    if (!takeable(ctx.layers, of.shape.kind)) continue;
    const o = outlineOf(ctx.doc, of.shape, of.hole ? true : undefined);
    if (o === undefined) continue;
    const on = ON_MARK_PX / Math.max(ctx.zoom, 1e-6);
    const hit = hitOf(o, marks, p, reach, on);
    if (hit === undefined) continue;
    // a mark the press lands right on before every tier
    const [t, d] = [hit.kind === "mark" && far(hit) <= on ? -1 : tier(hit), far(hit)];
    if (best === undefined || t < best.tier || (t === best.tier && d < best.d)) best = { of, hit, tier: t, d };
  }
  return best === undefined ? undefined : { of: best.of, hit: best.hit };
}

/** An outline's points as a gesture starts from them. */
function pointsOf(doc: SkinDoc, of: Of): EditPoint[] {
  const o = outlineOf(doc, of.shape, of.hole ? true : undefined);
  return o?.kind === "ring" ? readRing(o.ring) : [];
}

/** A step's label: the gesture's words on the shape (`{}` where the shape goes, else after "of"), its partner named
 *  with it in mirror mode. */
function labelOf(doc: SkinDoc, verb: string, of: Of, applied: Applied | null): string {
  const p = applied?.partner;
  const shape =
    p === undefined || sameShape(p.ref, of.shape)
      ? shapeWords(doc, of.shape)
      : `${shortName(doc, of.shape)} and ${shortName(doc, p.ref)}`;
  return verb.includes("{}") ? verb.replace("{}", shape) : `${verb} of ${shape}`;
}

/** The selection after an edit of `of`: its nodes renumbered, deleted ones dropped, added points selected where
 *  `pick` says. */
function followed(sel: Selection, of: Of, own: Edited, pickAdded = false): Selection {
  const kept = sel.nodes.flatMap((n): NodeRef[] => {
    if (!onOutline(n, of) || n.handle.kind === "corner") return [n];
    const i = own.map[n.handle.i] ?? -1;
    return i < 0 ? [] : [nodeOf(of, { ...n.handle, i })];
  });
  const added = pickAdded ? own.added.map((i) => nodeOf(of, { kind: "point", i })) : [];
  return { shapes: sel.shapes, nodes: pickAdded && added.length > 0 ? added : kept };
}

/** What a gesture under the mirror gave, as the tool gives it back (a refusal said, the step otherwise). */
function out(
  state: PointsState,
  doc0: SkinDoc,
  of: Of,
  verb: string,
  applied: Applied | { readonly refused: string },
  sel: Selection,
  group: string | undefined,
  pickAdded = false,
  sayIt = true,
): ToolOut<PointsState> {
  if ("refused" in applied) return { state, said: applied.refused, handled: true };
  const partner = applied.partner?.ref;
  // what the gesture changed besides: a partner written anew, rounded corners turned into curve points
  const unrounded = applied.own.unrounded.length;
  const words = [applied.said, unrounded > 0 ? unroundWords(unrounded) : undefined].filter((w) => w !== undefined);
  const said = sayIt && words.length > 0 ? words.join(" · ") : undefined;
  return {
    state,
    doc: applied.doc,
    step: { label: labelOf(doc0, verb, of, applied), ...(group === undefined ? {} : { group }) },
    selection: followed(sel, of, applied.own, pickAdded),
    ghost: group === "drag" && applied.ghosts.length > 0 ? applied.ghosts : null,
    ...(partner === undefined || sameShape(partner, of.shape) ? {} : { partners: [partner] }),
    ...(said === undefined ? {} : { said }),
    handled: true,
  };
}

/** The points selected on the outline `of`. */
const selectedPoints = (sel: Selection, of: Of): number[] =>
  sel.nodes
    .filter((n) => onOutline(n, of) && n.handle.kind === "point")
    .map((n) => (n.handle.kind === "point" ? n.handle.i : -1));

function pointOutlines(sel: Selection): { readonly of: Of; readonly indices: number[] }[] {
  const out: { of: Of; indices: number[] }[] = [];
  for (const n of sel.nodes) {
    if (n.handle.kind !== "point") continue;
    const of = { shape: n.shape, hole: n.hole === true };
    let e = out.find((x) => onOutline(n, x.of));
    if (e === undefined) {
      e = { of, indices: [] };
      out.push(e);
    }
    e.indices.push(n.handle.i);
  }
  return out;
}

/** Whether a shape that is its own partner takes a gesture of `of`, and how (to keep its axis points on the axis). */
function selfOf(m: Mirror | null, doc: SkinDoc, of: Of) {
  const take = partnerTake(m, doc, of.shape, of.hole);
  return m !== null && take?.self === true && take.answer !== null ? { axis: m.axis, answer: take.answer } : null;
}

/** A double-click on what `hit` is. */
function doubleClick(ctx: ToolCtx, of: Of, hit: Hit, m: Mirror | null): ToolOut<PointsState> {
  const points = pointsOf(ctx.doc, of);
  const n = points.length;
  const apply = (g: Parameters<typeof applyRing>[3]) => applyRing(ctx.doc, of.shape, of.hole, g, m);
  if (hit.kind === "side")
    return out(
      IDLE,
      ctx.doc,
      of,
      "add a point to a side",
      apply(splitGesture(hit.side, hit.t, n)),
      ctx.selection,
      undefined,
      true,
    );
  if (hit.kind === "arc")
    return out(
      IDLE,
      ctx.doc,
      of,
      "add a point to a rounded corner",
      apply(splitCornerGesture(hit.point, hit.t, n)),
      ctx.selection,
      undefined,
      true,
    );
  const h = hit.mark.handle;
  if (h.kind === "point") {
    const p = points[h.i];
    const verb = p?.smooth === true ? "make a point of {} a corner" : "smooth a point";
    return out(
      IDLE,
      ctx.doc,
      of,
      verb,
      apply(toggleGesture(h.i, n)),
      { shapes: ctx.selection.shapes, nodes: [nodeOf(of, h)] },
      undefined,
    );
  }
  if (h.kind === "radius")
    return out(
      IDLE,
      ctx.doc,
      of,
      "make a corner sharp",
      apply(radiusGesture([h.i], () => 0, n)),
      ctx.selection,
      undefined,
    );
  return { state: IDLE, handled: true };
}

/** Idle over `hover`: the side under the pointer kept for Shift+L, the last press (`tap`) for a double-click. */
function idleAt(tap: string | undefined, hover: Hover): { readonly state: PointsState; readonly hover: Hover } {
  const t = hover.target;
  const side = t?.kind === "side" ? { of: { shape: t.shape, hole: t.hole === true }, side: t.side } : undefined;
  return {
    state: { kind: "idle", ...(tap === undefined ? {} : { tap }), ...(side === undefined ? {} : { side }) },
    hover,
  };
}

function hoverAt(e: PointerIn, ctx: ToolCtx): Hover {
  const found = hitAll(ctx, e.at, reachOf(e, ctx));
  if (found !== undefined) {
    const { of, hit } = found;
    if (hit.kind === "side")
      return {
        target: {
          kind: "side",
          shape: of.shape,
          ...(of.hole ? { hole: true as const } : {}),
          side: hit.side,
          at: hit.at,
        },
        cursor: BEND_CURSOR,
        words: "Drag: bend · Shift+L: straight",
      };
    if (hit.kind === "arc")
      return {
        target: {
          kind: "arc",
          shape: of.shape,
          ...(of.hole ? { hole: true as const } : {}),
          point: hit.point,
          at: hit.at,
        },
        cursor: "pointer",
        words: "Drag: round the corner · double-click: add a point",
      };
    const h = hit.mark.handle;
    const target = { kind: "node" as const, node: nodeOf(of, h) };
    switch (h.kind) {
      case "point": {
        const p = pointsOf(ctx.doc, of)[h.i];
        const to = p?.smooth === true ? "corner" : "smooth";
        return { target, cursor: "default", words: `Drag: move point ${String(h.i + 1)} · double-click: ${to}` };
      }
      case "in":
      case "out":
        return { target, cursor: "default", words: "Drag: move the handle · Shift: 15° steps" };
      case "radius":
        return { target, cursor: "default", words: "Drag: round the corner · [ ]: step" };
      case "control":
        return { target, cursor: "default", words: "Drag: move the control point" };
      default:
        return { target, cursor: "default", words: "" };
    }
  }
  const shape = shapeAt(e, ctx);
  if (shape !== undefined)
    return {
      target: { kind: "shape", ref: shape },
      cursor: "default",
      words: `${shapeWords(ctx.doc, shape)}: click for its points`,
    };
  const locked = lockedUnder(e, ctx);
  return { target: null, cursor: "default", words: locked === undefined ? POINTS_WORDS : lockedWords(locked) };
}

function inMarquee(ctx: ToolCtx, e: Extent): NodeRef[] {
  const out: NodeRef[] = [];
  for (const { of } of outlinesOf(ctx)) {
    // a locked list's shape: none of its points
    if (!takeable(ctx.layers, of.shape.kind)) continue;
    pointsOf(ctx.doc, of).forEach((p, i) => {
      if (p.at[0] >= e[0] && p.at[0] <= e[2] && p.at[1] >= e[1] && p.at[1] <= e[3])
        out.push(nodeOf(of, { kind: "point", i }));
    });
  }
  return out;
}

/** The drag of a press, from its document `base`. */
function dragOf(s: Extract<PointsState, { kind: "press" }>, e: PointerIn, ctx: ToolCtx): ToolOut<PointsState> {
  const t = s.took;
  // what a gesture says (a partner rewritten, a shape with none) is said once, at its first move
  const first = !s.dragging;
  const d: Pt = [e.at[0] - s.at[0], e.at[1] - s.at[1]];
  const next = { ...s, dragging: true };
  const ofCtx = { ...ctx, doc: s.base };
  if (t.kind === "marquee") {
    const ext: Extent = [
      Math.min(s.at[0], e.at[0]),
      Math.min(s.at[1], e.at[1]),
      Math.max(s.at[0], e.at[0]),
      Math.max(s.at[1], e.at[1]),
    ];
    return { state: next, marquee: ext };
  }
  const points = pointsOf(s.base, t.of);
  const n = points.length;
  const apply = (g: Parameters<typeof applyRing>[3]) => applyRing(s.base, t.of.shape, t.of.hole, g, s.mirror);
  switch (t.kind) {
    case "points": {
      const from = points[t.grabbed]?.at ?? s.at;
      let by = e.shift ? lockedWay(d) : d;
      const own = points.filter((_, i) => !t.indices.includes(i)).map((p) => p.at);
      const snapped = snapFor(
        [from[0] + by[0], from[1] + by[1]],
        e,
        ofCtx,
        [t.of.shape],
        s.base,
        { points: own },
        s.held,
      );
      by = [snapped.at[0] - from[0], snapped.at[1] - from[1]];
      const g = movePointsGesture(t.indices, points, by, selfOf(s.mirror, s.base, t.of));
      const verb = t.indices.length > 1 ? `move ${String(t.indices.length)} points` : "move a point";
      const done = out(
        { ...next, held: snapped.held ?? {} },
        s.base,
        t.of,
        verb,
        apply(g),
        s.click,
        "drag",
        false,
        first,
      );
      return { ...done, guides: snapped.guides };
    }
    case "handle": {
      const p = points[t.i];
      const tip0: Pt = [t.tip[0] + d[0], t.tip[1] + d[1]];
      const snapped =
        p === undefined || e.shift ? { at: tip0, guides: [] } : snapHandleFor(tip0, p.at, e, ofCtx, s.base);
      const g = moveHandleGesture(t.i, t.which, snapped.at, e.shift, n);
      const done = out(next, s.base, t.of, "move a handle", apply(g), s.click, "drag", false, first);
      if (p?.smooth !== true || done.doc === undefined) return { ...done, guides: snapped.guides };
      return {
        ...done,
        guides: snapped.guides,
        hover: { target: null, cursor: "default", words: SMOOTH_HANDLE_WORDS },
      };
    }
    case "side": {
      const g = bendGesture(t.side, t.t, [t.spot[0] + d[0], t.spot[1] + d[1]], n);
      return out(next, s.base, t.of, "bend a side", apply(g), s.click, "drag", false, first);
    }
    case "radius": {
      const along = d[0] * t.way[0] + d[1] * t.way[1];
      const r = Math.max(0, t.r0 + along * t.k);
      const every = e.shift ? points.map((_, i) => i).filter((i) => roundable(points, i)) : [t.i];
      const g = radiusGesture(every, () => r, n);
      const cap = radiusCap(points, t.i) ?? 0;
      const done = out(
        next,
        s.base,
        t.of,
        e.shift ? "round every corner" : "round a corner",
        apply(g),
        s.click,
        "drag",
        false,
        first,
      );
      if (done.doc === undefined) return done;
      // the radius beside its dot as it stands now
      const now = pointsOf(done.doc, t.of);
      const at = radiusDotAt(now, t.i, ctx.zoom, ctx.finger === true) ?? now[t.i]?.at ?? s.at;
      const readout = { at, words: radiusWords(now[t.i]?.r ?? 0) };
      return r > cap ? { ...done, readout, said: capWords(cap) } : { ...done, readout };
    }
    case "control": {
      const g = controlGesture(t.i, [t.at[0] + d[0], t.at[1] + d[1]], n);
      return out(next, s.base, t.of, "move a control point", apply(g), s.click, "drag", false, first);
    }
  }
}

/** The locked layer a press of `e` lands on (`./common.ts`'s `lockedUnder`), as a marquee's press keeps it. */
function lockedOf(e: PointerIn, ctx: ToolCtx): { readonly locked?: Layer } {
  const locked = lockedUnder(e, ctx);
  return locked === undefined ? {} : { locked };
}

function pressAt(s: Extract<PointsState, { kind: "idle" }>, e: PointerIn, ctx: ToolCtx): ToolOut<PointsState> {
  const m = mirrorFor(ctx);
  const found = hitAll(ctx, e.at, reachOf(e, ctx));
  const tap = found === undefined ? "" : tapOf(found.of, found.hit);
  const base = { at: e.at, pointer: e.pointer, base: ctx.doc, dragging: false, held: {}, mirror: m, tap } as const;
  // a double-click only where the press before took the same thing
  if (found !== undefined && e.clicks >= 2 && s.tap === tap)
    return { ...doubleClick(ctx, found.of, found.hit, m), hover: null };
  if (found !== undefined) {
    const { of, hit } = found;
    if (hit.kind === "side") {
      // a click on a side selects its two ends (Shift+L straightens it); a drag bends it
      const n = pointsOf(ctx.doc, of).length;
      const ends = [nodeOf(of, { kind: "point", i: hit.side }), nodeOf(of, { kind: "point", i: (hit.side + 1) % n })];
      const click: Selection = { shapes: ctx.selection.shapes, nodes: ends };
      return {
        state: { kind: "press", took: { kind: "side", of, side: hit.side, t: hit.t, spot: hit.at }, click, ...base },
        hover: null,
      };
    }
    if (hit.kind === "arc") {
      const points = pointsOf(ctx.doc, of);
      const k = radiusPerPixel(points, hit.point);
      const way = bisectorOf(points, hit.point);
      if (k === undefined || way === undefined) return { state: IDLE };
      const took: Took = { kind: "radius", of, i: hit.point, r0: points[hit.point]?.r ?? 0, k, way };
      return { state: { kind: "press", took, click: ctx.selection, ...base }, hover: null };
    }
    const h = hit.mark.handle;
    const node = nodeOf(of, h);
    const points = pointsOf(ctx.doc, of);
    switch (h.kind) {
      case "point": {
        const already = ctx.selection.nodes.some((x) => sameNode(x, node));
        const others = ctx.selection.nodes.filter((x) => !sameNode(x, node));
        const nodes = e.shift
          ? already
            ? others
            : [...ctx.selection.nodes, node]
          : already
            ? ctx.selection.nodes
            : [node];
        const click: Selection = { shapes: ctx.selection.shapes, nodes: e.shift ? nodes : [node] };
        const sel: Selection = { shapes: ctx.selection.shapes, nodes };
        const indices = selectedPoints(sel, of);
        const took: Took = { kind: "points", of, grabbed: h.i, indices: indices.includes(h.i) ? indices : [h.i] };
        return { state: { kind: "press", took, click, ...base }, selection: sel, hover: null };
      }
      case "in":
      case "out": {
        const p = points[h.i];
        if (p === undefined) return { state: IDLE };
        const tip: Pt = [p.at[0] + p[h.kind][0], p.at[1] + p[h.kind][1]];
        const sel: Selection = { shapes: ctx.selection.shapes, nodes: [node] };
        return {
          state: { kind: "press", took: { kind: "handle", of, i: h.i, which: h.kind, tip }, click: sel, ...base },
          selection: sel,
          hover: null,
        };
      }
      case "radius": {
        const k = radiusPerPixel(points, h.i);
        const way = bisectorOf(points, h.i);
        if (k === undefined || way === undefined) return { state: IDLE };
        const sel: Selection = { shapes: ctx.selection.shapes, nodes: [nodeOf(of, { kind: "point", i: h.i })] };
        const took: Took = { kind: "radius", of, i: h.i, r0: points[h.i]?.r ?? 0, k, way };
        return { state: { kind: "press", took, click: sel, ...base }, selection: sel, hover: null };
      }
      case "control": {
        const sel: Selection = { shapes: ctx.selection.shapes, nodes: [node] };
        return {
          state: { kind: "press", took: { kind: "control", of, i: h.i, at: hit.mark.at }, click: sel, ...base },
          selection: sel,
          hover: null,
        };
      }
      default:
        return { state: IDLE };
    }
  }
  // nothing selected under the press: a click selects another shape; the picture starts a marquee
  const shape = shapeAt(e, ctx);
  const click: Selection =
    shape === undefined ? { shapes: ctx.selection.shapes, nodes: [] } : { shapes: [shape], nodes: [] };
  return {
    state: { kind: "press", took: { kind: "marquee", add: e.shift, take: e.alt, ...lockedOf(e, ctx) }, click, ...base },
    hover: null,
  };
}

function keyOf(s: PointsState, e: KeyIn, ctx: ToolCtx): ToolOut<PointsState> {
  // an arrow released: its run of nudges is said (the history still joins a run within a second into one step)
  if (e.type === "up") return ARROWS[e.key] === undefined ? { state: s } : { state: s, close: true, handled: true };
  const sel = ctx.selection;
  if (e.key === "Escape") {
    if (s.kind === "press")
      return {
        state: IDLE,
        ...(s.dragging ? { discard: true } : {}),
        guides: [],
        marquee: null,
        ghost: null,
        handled: true,
      };
    return sel.nodes.length > 0
      ? { state: IDLE, selection: { shapes: sel.shapes, nodes: [] }, handled: true }
      : { state: IDLE, tool: "select", handled: true };
  }
  if (e.key === "Enter")
    return { state: IDLE, tool: "select", selection: { shapes: sel.shapes, nodes: [] }, handled: true };
  const m = mirrorFor(ctx);
  const outlines = pointOutlines(sel);
  if (e.mod && (e.code === "KeyA" || e.key.toLowerCase() === "a")) {
    const nodes = outlinesOf(ctx).flatMap(({ of }) =>
      pointsOf(ctx.doc, of).map((_, i) => nodeOf(of, { kind: "point", i })),
    );
    return { state: s, selection: { shapes: sel.shapes, nodes }, handled: true };
  }
  const clip = clipboardKey(e, ctx, m, stepShapesWords);
  if (clip !== undefined) return { state: s, ...clip };
  if (e.key === "Delete" || e.key === "Backspace") {
    const [first] = outlines;
    if (first !== undefined) {
      const n = pointsOf(ctx.doc, first.of).length;
      const self = selfOf(m, ctx.doc, first.of)?.answer ?? null;
      const applied = applyRing(ctx.doc, first.of.shape, first.of.hole, deleteGesture(first.indices, n, self), m);
      const verb =
        first.indices.length === 1
          ? `delete point ${String((first.indices[0] ?? 0) + 1)}`
          : `delete ${String(first.indices.length)} points`;
      const done = out(s, ctx.doc, first.of, verb, applied, sel, undefined);
      if (done.doc === undefined) return done;
      // the hint offers Undo; the live region says the step
      const hover = { target: null, cursor: "default", words: undoOffer(done.step?.label ?? verb) };
      return { ...done, selection: { shapes: sel.shapes, nodes: [] }, hover };
    }
    const shapes = sel.shapes.filter((r) => r.kind !== "frame");
    if (shapes.length === 0) return { state: s, handled: true };
    const partners = shapes.flatMap((r) => {
      const t = partnerTake(m, ctx.doc, r);
      return t === undefined || t.self || shapes.some((x) => sameShape(x, t.ref)) ? [] : [t.ref];
    });
    const [one] = shapes;
    const [two] = partners;
    const label =
      one !== undefined && two !== undefined && shapes.length === 1
        ? `delete ${shortName(ctx.doc, one)} and ${shortName(ctx.doc, two)}`
        : shapes.length === 1 && one !== undefined
          ? `delete ${shapeWords(ctx.doc, one)}`
          : `delete ${String(shapes.length + partners.length)} shapes`;
    return {
      state: s,
      doc: withoutShapes(ctx.doc, [...shapes, ...partners]),
      step: { label },
      selection: NONE,
      hover: { target: null, cursor: "default", words: undoOffer(label) },
      handled: true,
    };
  }
  const arrow = ARROWS[e.key];
  if (arrow !== undefined) {
    const k = e.shift ? 10 : e.alt ? 0.1 : 1;
    const by: Pt = [arrow[0] * k, arrow[1] * k];
    const [first] = outlines;
    if (first !== undefined) {
      const points = pointsOf(ctx.doc, first.of);
      const g = movePointsGesture(first.indices, points, by, selfOf(m, ctx.doc, first.of));
      const verb = first.indices.length > 1 ? `nudge ${String(first.indices.length)} points` : "nudge a point";
      return out(
        s,
        ctx.doc,
        first.of,
        verb,
        applyRing(ctx.doc, first.of.shape, first.of.hole, g, m),
        sel,
        nudgeGroup(sel),
      );
    }
    const handle = sel.nodes.find((n) => n.handle.kind === "in" || n.handle.kind === "out");
    if (handle !== undefined && (handle.handle.kind === "in" || handle.handle.kind === "out")) {
      const of = { shape: handle.shape, hole: handle.hole === true };
      const points = pointsOf(ctx.doc, of);
      const p = points[handle.handle.i];
      if (p === undefined) return { state: s, handled: true };
      const h = p[handle.handle.kind];
      const tip: Pt = [p.at[0] + h[0] + by[0], p.at[1] + h[1] + by[1]];
      const g = moveHandleGesture(handle.handle.i, handle.handle.kind, tip, false, points.length);
      return out(s, ctx.doc, of, "nudge a handle", applyRing(ctx.doc, of.shape, of.hole, g, m), sel, nudgeGroup(sel));
    }
    if (sel.shapes.length > 0) {
      // the shapes whole, mirror mode's partners with them and named in the step ("nudge 4 and 6")
      const moved = moveBoth(ctx.doc, sel.shapes, by, m);
      return {
        state: s,
        doc: moved.doc,
        step: { label: stepWords(ctx.doc, "nudge", sel.shapes, moved.partners), group: nudgeGroup(sel) },
        ...(moved.partners.length === 0 ? {} : { partners: moved.partners }),
        ...(moved.said === undefined || e.repeat ? {} : { said: moved.said }),
        handled: true,
      };
    }
    return { state: s, pan: panOf(arrow, e.shift), handled: true };
  }
  if (e.key === "Tab") {
    const [shape] = sel.shapes;
    if (shape === undefined) return { state: s };
    const of: Of = { shape, hole: false };
    const stops: NodeRef[] = [];
    pointsOf(ctx.doc, of).forEach((p, i) => {
      stops.push(nodeOf(of, { kind: "point", i }));
      if (!isNone(p.in)) stops.push(nodeOf(of, { kind: "in", i }));
      if (!isNone(p.out)) stops.push(nodeOf(of, { kind: "out", i }));
    });
    if (stops.length === 0) return { state: s, handled: true };
    const [now] = sel.nodes;
    const at = now === undefined ? -1 : stops.findIndex((x) => sameNode(x, now));
    const next = e.shift ? stops[at <= 0 ? stops.length - 1 : at - 1] : stops[(at + 1) % stops.length];
    return { state: s, selection: { shapes: sel.shapes, nodes: next === undefined ? [] : [next] }, handled: true };
  }
  if (e.key === "[" || e.key === "]") {
    const [first] = outlines;
    if (first === undefined) return { state: s };
    const points = pointsOf(ctx.doc, first.of);
    const step = e.key === "]" ? 0.5 : -0.5;
    const g = radiusGesture(first.indices, (i) => (points[i]?.r ?? 0) + step, points.length);
    return out(
      s,
      ctx.doc,
      first.of,
      "round a corner",
      applyRing(ctx.doc, first.of.shape, first.of.hole, g, m),
      sel,
      "radius",
    );
  }
  if (e.shift && !e.mod && (e.code === "KeyL" || e.key.toLowerCase() === "l")) {
    const hovered = s.kind === "idle" ? s.side : undefined;
    const [sel1] = outlines;
    const pair = sel1?.indices.some((i) => sel1.indices.includes((i + 1) % pointsOf(ctx.doc, sel1.of).length)) === true;
    if (!pair && hovered !== undefined) {
      const n = pointsOf(ctx.doc, hovered.of).length;
      const g = straightenGesture([hovered.side], n);
      const done = applyRing(ctx.doc, hovered.of.shape, hovered.of.hole, g, m);
      return out(s, ctx.doc, hovered.of, "straighten a side", done, sel, undefined);
    }
    const [first] = outlines;
    if (first === undefined)
      return { state: s, said: "Point at a side, or select its two points, to make it straight", handled: true };
    const n = pointsOf(ctx.doc, first.of).length;
    const sides = first.indices.filter((i) => first.indices.includes((i + 1) % n));
    if (sides.length === 0)
      return { state: s, said: "Select the two points of a side to make it straight", handled: true };
    return out(
      s,
      ctx.doc,
      first.of,
      "straighten a side",
      applyRing(ctx.doc, first.of.shape, first.of.hole, straightenGesture(sides, n), m),
      sel,
      undefined,
    );
  }
  return { state: s };
}

export const pointsTool: Tool<PointsState> = {
  id: "points",
  words: POINTS_WORDS,
  start: () => IDLE,
  pointer(s, e, ctx) {
    if (e.type === "cancel")
      return s.kind === "press" && s.dragging
        ? { state: IDLE, discard: true, guides: [], ghost: null, marquee: null }
        : { state: IDLE };
    if (s.kind === "idle") {
      if (e.type === "down") return pressAt(s, e, ctx);
      return e.type === "move" ? idleAt(s.tap, hoverAt(e, ctx)) : { state: s };
    }
    // released: the hover where the pointer is now; the press's target kept for a double-click where it was a click (a
    // drag is no click)
    if (released(e)) {
      // a click on a locked list's shape: nothing taken, the selection kept, the reason said
      if (!s.dragging && s.took.kind === "marquee" && s.took.locked !== undefined)
        return { ...idleAt(s.tap, hoverAt(e, ctx)), said: lockedWords(s.took.locked) };
      if (!s.dragging) return { ...idleAt(s.tap, hoverAt(e, { ...ctx, selection: s.click })), selection: s.click };
      if (s.took.kind === "marquee") {
        const ext: Extent = [
          Math.min(s.at[0], e.at[0]),
          Math.min(s.at[1], e.at[1]),
          Math.max(s.at[0], e.at[0]),
          Math.max(s.at[1], e.at[1]),
        ];
        const within = inMarquee(ctx, ext);
        const nodes = s.took.take
          ? ctx.selection.nodes.filter((n) => !within.some((w) => sameNode(w, n)))
          : s.took.add
            ? [...ctx.selection.nodes, ...within.filter((w) => !ctx.selection.nodes.some((n) => sameNode(n, w)))]
            : within;
        return {
          ...idleAt(undefined, hoverAt(e, ctx)),
          selection: { shapes: ctx.selection.shapes, nodes },
          marquee: null,
        };
      }
      return { ...idleAt(undefined, hoverAt(e, ctx)), close: true, guides: [], ghost: null, readout: null };
    }
    if (e.type !== "move") return { state: s };
    if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
    return dragOf(s, e, ctx);
  },
  key: keyOf,
};

/** A shape's point `i` as a node, for the tests and the session's Tab (`../marks.ts`'s point handle). */
export const pointNode = (shape: ShapeRef, i: number, hole = false): NodeRef =>
  nodeOf({ shape, hole }, { kind: "point", i });

/** The answering point of point `i` under the mirror (the marks' teal crosses); none where the partner does not
 *  answer. */
export function answeringPoint(m: Mirror | null, doc: SkinDoc, shape: ShapeRef, i: number): NodeRef | undefined {
  const take = partnerTake(m, doc, shape);
  if (take?.answer == null || !take.answers) return undefined;
  const o = outlineOf(doc, shape);
  const n = o?.kind === "ring" ? o.ring.length : 0;
  return nodeOf({ shape: take.ref, hole: false }, { kind: "point", i: answerPoint(take.answer, i, n) });
}
