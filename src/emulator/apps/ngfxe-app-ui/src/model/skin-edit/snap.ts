// SPDX-License-Identifier: MPL-2.0
// Snapping: what is moved lined up with what is near it, guides drawn while it holds. Each kind has its switch
// (`./tools/tool.ts`'s `Snapping`); holding Ctrl (⌘) turns all off (`./tools/common.ts`'s `snapOff`).
//
// - **A shape moved** (`snapMove`) lines up by its own sides, middles and anchors (never the pointer), each axis alone,
//   with other shapes, the frame, the centre line, or the gap its neighbours keep; each guide says the gap in pixels
//   and, with a scale, millimetres.
// - **A point** (`snapPoint`) goes onto another shape's anchor or middle, else its edge, else each axis alone onto a
//   line; the edited outline's own anchors count (`own`).
// - **A handle** (`snapHandle`) only level or plumb with its anchor.
//
// A snap takes within [`SNAP_PX`] screen pixels and holds until the pointer leads it past [`LET_GO_PX`] (`Held`), so a
// drag neither hops nor clings. Moved shapes and hidden or locked layers offer no target.

import {
  outlineOf,
  sameShape,
  shapesOf,
  viewAt,
  type Outline,
  type Pt,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "./document";
import type { Axis as MirrorAxis } from "./axis";
import { chordsOf, dist, extentOf, middleOf, nearestOnSegment, type Extent } from "./geom";
import { axisXAt, centreLineOf } from "./partners";
import { readRing } from "./ring-edit";
import { layerOf, type LayerView } from "./pick";
import type { Guide, Snapping } from "./tools/tool";

/** An outline's anchors: a ring's points' positions, a box's corners. */
function nodesOf(o: Outline): Pt[] {
  if (o.kind === "box") return [...chordsOf(o)];
  return readRing(o.ring).map((p) => p.at);
}

/** How far a snap reaches before it is taken, screen pixels. */
export const SNAP_PX = 6;

/** How far a snap taken lets the pointer lead it before it lets go, screen pixels. */
export const LET_GO_PX = 8;

/** What a snap needs to know. */
export interface SnapCtx {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly snapping: Snapping;
  /** The layers shown and locked: a hidden or locked layer's shapes are none of the targets. */
  readonly layers: LayerView;
  /** Screen pixels a picture pixel. */
  readonly zoom: number;
  /** Snapping held off (its modifier held): none while it is. */
  readonly off: boolean;
  /** The shapes being moved or drawn: none of the targets. */
  readonly exclude: readonly ShapeRef[];
  /** The session's axis, the centre line where it is told one (else the view's as it opens). */
  readonly axis?: MirrorAxis;
}

/** The centre line's `x` at the height `y`: the session's axis there, else the view's centre line. */
function centreX(ctx: SnapCtx, y: number): number {
  return ctx.axis === undefined ? centreLineOf(ctx.doc, ctx.view) : axisXAt(ctx.axis, y);
}

/** A line a snap holds to, on one axis: where it is, and which of what is moved is on it. */
export interface HeldLine {
  readonly at: number;
  readonly feature: number;
}

/** What a snap holds to across a gesture's moves, each axis on its own (none: nothing held). */
export interface Held {
  readonly x?: HeldLine;
  readonly y?: HeldLine;
}

/** A point snapped, the guides that show to what, and what it holds to. */
export interface Snapped {
  readonly at: Pt;
  readonly guides: readonly Guide[];
  readonly held?: Held;
}

/** A move snapped: how far it goes now, the guides, and what it holds to. */
export interface MoveSnapped {
  readonly by: Pt;
  readonly guides: readonly Guide[];
  readonly held: Held;
}

/** A shape a snap may take: its extent and its anchors (each outline of it: a cap's hole too), and its rings. */
interface Target {
  readonly e: Extent;
  readonly points: readonly Pt[];
  readonly rings: readonly (readonly Pt[])[];
}

/** The shapes the snaps may take: on a layer shown and not locked, not moved, not the frame, of some size. */
function targetsOf(ctx: SnapCtx): Target[] {
  const out: Target[] = [];
  for (const s of shapesOf(ctx.doc, ctx.view)) {
    const l = layerOf(s.kind);
    if (s.kind === "frame" || !ctx.layers.shown[l] || ctx.layers.locked[l] || ctx.exclude.some((e) => sameShape(e, s)))
      continue;
    const outlines = [outlineOf(ctx.doc, s), s.kind === "cap" ? outlineOf(ctx.doc, s, true) : undefined].filter(
      (o): o is Outline => o !== undefined,
    );
    for (const o of outlines) {
      const e = extentOf(o);
      // an outline of no size is nothing to line up with
      if (e[2] - e[0] <= 0 && e[3] - e[1] <= 0) continue;
      out.push({ e, points: nodesOf(o), rings: [chordsOf(o)] });
    }
  }
  return out;
}

/** An axis: 0 x, 1 y. */
type Axis = 0 | 1;

/** A line of an axis a snap may take: where it is, and the extent of what it belongs to (its guide's span, the gap its
 *  label says); a gap's own label where it is an equal gap's. */
interface Line {
  readonly at: number;
  readonly of: Extent | null;
}

/** The lines of `axis` the targets give: each one's sides, middle and anchors. */
function linesOf(targets: readonly Target[], axis: Axis): Line[] {
  const out: Line[] = [];
  for (const t of targets) {
    const [lo, hi] = axis === 0 ? [t.e[0], t.e[2]] : [t.e[1], t.e[3]];
    out.push({ at: lo, of: t.e }, { at: (lo + hi) / 2, of: t.e }, { at: hi, of: t.e });
    for (const p of t.points) out.push({ at: p[axis], of: t.e });
  }
  return out;
}

/** An extent's side of an axis: its low and high ends. */
const span = (e: Extent, axis: Axis): [number, number] => (axis === 0 ? [e[0], e[2]] : [e[1], e[3]]);

/** An extent moved by `by`. */
const shifted = (e: Extent, by: Pt): Extent => [e[0] + by[0], e[1] + by[1], e[2] + by[0], e[3] + by[1]];

/** The gap between two extents along the axis other than `axis` (they lie apart that way), where there is one. */
function gapAcross(a: Extent, b: Extent, axis: Axis): number | null {
  const o: Axis = axis === 0 ? 1 : 0;
  const [a0, a1] = span(a, o);
  const [b0, b1] = span(b, o);
  const g = Math.max(b0 - a1, a0 - b1);
  return g > 1e-9 ? g : null;
}

/** A distance in words, for a guide: its pixels (to a tenth) and, where the view has a scale (picture pixels a
 *  millimetre), its millimetres. */
export function gapWords(px: number, scale: number | undefined): string {
  const r = (n: number) => String(Math.round(n * 10) / 10);
  return scale === undefined || scale <= 0 ? `${r(px)} px` : `${r(px)} px · ${r(px / scale)} mm`;
}

/** A candidate of one axis: how far it moves what is moved, the line its feature comes to, which feature, its guides. */
interface Candidate {
  readonly d: number;
  readonly at: number;
  readonly feature: number;
  readonly guides: readonly Guide[];
}

/** The union of the extents of `refs`' outlines (a cap's hole among them), and their anchors. */
function movedOf(ctx: SnapCtx, refs: readonly ShapeRef[]): { e: Extent; points: Pt[] } | null {
  let e: Extent | null = null;
  const points: Pt[] = [];
  for (const r of refs) {
    const outlines = [outlineOf(ctx.doc, r), r.kind === "cap" ? outlineOf(ctx.doc, r, true) : undefined];
    for (const o of outlines) {
      if (o === undefined) continue;
      const x = extentOf(o);
      e = e === null ? x : [Math.min(e[0], x[0]), Math.min(e[1], x[1]), Math.max(e[2], x[2]), Math.max(e[3], x[3])];
      points.push(...nodesOf(o));
    }
  }
  return e === null ? null : { e, points };
}

/** The shapes `refs` moved by `by`, snapped: each axis (but a Shift-locked one) onto the nearest line its sides,
 *  middle or anchors reach, or an equal gap in its row; the guides; what it holds to. */
export function snapMove(ctx: SnapCtx, refs: readonly ShapeRef[], by: Pt, held: Held = {}, lock?: Axis): MoveSnapped {
  const s = ctx.snapping;
  const moved = ctx.off || (!s.shapes && !s.centre) ? null : movedOf(ctx, refs);
  if (moved === null) return { by, guides: [], held: {} };
  const reach = SNAP_PX / Math.max(ctx.zoom, 1e-6);
  const letGo = LET_GO_PX / Math.max(ctx.zoom, 1e-6);
  const v = viewAt(ctx.doc, ctx.view);
  const scale = v?.scale;
  const frame: Extent | null =
    v === undefined ? null : [v.frame[0], v.frame[1], v.frame[0] + v.frame[2], v.frame[1] + v.frame[3]];
  const targets = s.shapes ? targetsOf(ctx) : [];
  const axisX = s.centre ? centreX(ctx, (moved.e[1] + moved.e[3]) / 2 + by[1]) : undefined;
  const out: [number, number] = [by[0], by[1]];
  const guides: Guide[] = [];
  const next: { x?: HeldLine; y?: HeldLine } = {};
  for (const axis of [0, 1] as const) {
    if (lock !== undefined && axis !== lock) continue;
    const m = shifted(moved.e, by);
    const [m0, m1] = span(m, axis);
    // what is moved, on this axis: its sides, its middle, its anchors
    const features = [m0, (m0 + m1) / 2, m1, ...moved.points.map((p) => p[axis] + by[axis])];
    const lines: Line[] = [...linesOf(targets, axis)];
    if (frame !== null && s.shapes) {
      const [f0, f1] = span(frame, axis);
      lines.push({ at: f0, of: null }, { at: (f0 + f1) / 2, of: null }, { at: f1, of: null });
    }
    if (axis === 0 && axisX !== undefined) lines.push({ at: axisX, of: null });
    const candidates: Candidate[] = [];
    features.forEach((f, feature) => {
      for (const l of lines) {
        const d = l.at - f;
        if (Math.abs(d) > letGo) continue;
        candidates.push({
          d,
          at: l.at,
          feature,
          guides: [lineGuide(l, shifted(m, axisBy(axis, d)), axis, scale, frame)],
        });
      }
    });
    if (s.shapes) candidates.push(...gapCandidates(targets, m, axis, letGo, scale));
    const h = axis === 0 ? held.x : held.y;
    const kept =
      h === undefined
        ? undefined
        : candidates
            .filter((c) => c.feature === h.feature && Math.abs(c.at - h.at) < 1e-6)
            .sort((a, b) => Math.abs(a.d) - Math.abs(b.d))[0];
    const best =
      kept ?? candidates.filter((c) => Math.abs(c.d) <= reach).sort((a, b) => Math.abs(a.d) - Math.abs(b.d))[0];
    if (best === undefined) continue;
    out[axis] += best.d;
    guides.push(...best.guides);
    next[axis === 0 ? "x" : "y"] = { at: best.at, feature: best.feature };
  }
  return { by: out, guides, held: next };
}

/** A move of `d` along `axis`. */
const axisBy = (axis: Axis, d: number): Pt => (axis === 0 ? [d, 0] : [0, d]);

/** A line's guide: along the line, over what is moved (`m`, snapped) and what it lines up with; labelled with the gap
 *  between them across the line, where they lie apart. */
function lineGuide(l: Line, m: Extent, axis: Axis, scale: number | undefined, frame: Extent | null): Guide {
  const o: Axis = axis === 0 ? 1 : 0;
  const along = l.of ?? frame ?? m;
  const lo = Math.min(span(m, o)[0], span(along, o)[0]);
  const hi = Math.max(span(m, o)[1], span(along, o)[1]);
  const from: Pt = axis === 0 ? [l.at, lo] : [lo, l.at];
  const to: Pt = axis === 0 ? [l.at, hi] : [hi, l.at];
  const gap = l.of === null ? null : gapAcross(m, l.of, axis);
  return gap === null ? { kind: "line", from, to } : { kind: "line", from, to, label: gapWords(gap, scale) };
}

/** The equal gaps of what is moved (`m`) along `axis`: in its row (the shapes beside it across the other axis), the
 *  gaps the others keep between them, taken from its neighbour on either side (or the middle between them), each
 *  within the let-go, with its guides: the gap made and the gap it matches, each labelled. */
function gapCandidates(
  targets: readonly Target[],
  m: Extent,
  axis: Axis,
  letGo: number,
  scale: number | undefined,
): Candidate[] {
  const o: Axis = axis === 0 ? 1 : 0;
  const [mo0, mo1] = span(m, o);
  const row = targets
    .map((t) => t.e)
    .filter((e) => span(e, o)[0] < mo1 && span(e, o)[1] > mo0)
    .sort((a, b) => span(a, axis)[0] - span(b, axis)[0]);
  const gaps: { g: number; a: Extent; b: Extent }[] = [];
  for (let i = 1; i < row.length; i++) {
    const [a, b] = [row[i - 1], row[i]];
    if (a === undefined || b === undefined) continue;
    const g = span(b, axis)[0] - span(a, axis)[1];
    if (g > 1e-9) gaps.push({ g, a, b });
  }
  const [m0, m1] = span(m, axis);
  const before = row
    .filter((e) => span(e, axis)[1] <= m0 + letGo)
    .sort((a, b) => span(b, axis)[1] - span(a, axis)[1])[0];
  const after = row
    .filter((e) => span(e, axis)[0] >= m1 - letGo)
    .sort((a, b) => span(a, axis)[0] - span(b, axis)[0])[0];
  // a gap's guide: across it, at the middle of the two shapes' overlap
  const gapGuide = (a: Extent, b: Extent, g: number): Guide => {
    const mid = (Math.max(span(a, o)[0], span(b, o)[0]) + Math.min(span(a, o)[1], span(b, o)[1])) / 2;
    const [x0, x1] = [span(a, axis)[1], span(b, axis)[0]];
    const from: Pt = axis === 0 ? [x0, mid] : [mid, x0];
    const to: Pt = axis === 0 ? [x1, mid] : [mid, x1];
    return { kind: "line", from, to, label: gapWords(g, scale) };
  };
  const out: Candidate[] = [];
  for (const { g, a, b } of gaps) {
    if (before !== undefined) {
      const d = span(before, axis)[1] + g - m0;
      const sm = shifted(m, axisBy(axis, d));
      if (Math.abs(d) <= letGo)
        out.push({ d, at: m0 + d, feature: 0, guides: [gapGuide(before, sm, g), gapGuide(a, b, g)] });
    }
    if (after !== undefined) {
      const d = span(after, axis)[0] - g - m1;
      const sm = shifted(m, axisBy(axis, d));
      if (Math.abs(d) <= letGo)
        out.push({ d, at: m1 + d, feature: 2, guides: [gapGuide(sm, after, g), gapGuide(a, b, g)] });
    }
  }
  if (before !== undefined && after !== undefined) {
    // the middle between its neighbours: its gaps either side alike
    const d = (span(before, axis)[1] + span(after, axis)[0]) / 2 - (m0 + m1) / 2;
    const sm = shifted(m, axisBy(axis, d));
    const g = span(sm, axis)[0] - span(before, axis)[1];
    if (Math.abs(d) <= letGo && g > 1e-9)
      out.push({ d, at: (m0 + m1) / 2 + d, feature: 1, guides: [gapGuide(before, sm, g), gapGuide(sm, after, g)] });
  }
  return out;
}

/** What a point snaps to beside the other shapes': the anchors of the outline being edited (but the one dragged). */
export interface Own {
  readonly points: readonly Pt[];
}

/** The point `p` snapped: onto an anchor or middle within reach; else a point of an edge; else each axis onto the
 *  centre line or another shape's lines. */
export function snapPoint(ctx: SnapCtx, p: Pt, own: Own = { points: [] }, held: Held = {}): Snapped {
  const s = ctx.snapping;
  if (ctx.off || (!s.shapes && !s.centre)) return { at: p, guides: [] };
  const reach = SNAP_PX / Math.max(ctx.zoom, 1e-6);
  const letGo = LET_GO_PX / Math.max(ctx.zoom, 1e-6);
  const v = viewAt(ctx.doc, ctx.view);
  const frame = v?.frame ?? [0, 0, 0, 0];
  const targets = s.shapes ? targetsOf(ctx) : [];
  const ownPoints = s.shapes ? own.points : [];
  // an anchor or a middle within reach: the point itself
  let best: Pt | undefined;
  for (const q of [...targets.flatMap((t) => [...t.points, middleOf(t.e)]), ...ownPoints])
    if (dist(p, q) <= reach && (best === undefined || dist(p, q) < dist(p, best))) best = q;
  if (best !== undefined) return { at: best, guides: [{ kind: "point", at: best }] };
  // a point of an edge within reach
  let edge: { at: Pt; from: Pt; to: Pt } | undefined;
  for (const ring of targets.flatMap((t) => t.rings)) {
    for (let i = 0; i < ring.length; i++) {
      const a = ring[i];
      const b = ring[(i + 1) % ring.length];
      if (a === undefined || b === undefined) continue;
      const q = nearestOnSegment(p, a, b);
      if (dist(p, q) <= reach && (edge === undefined || dist(p, q) < dist(p, edge.at)))
        edge = { at: q, from: a, to: b };
    }
  }
  if (edge !== undefined) return { at: edge.at, guides: [{ kind: "line", from: edge.from, to: edge.to }] };
  // x and y, each on its own: the centre line first, then the other shapes' lines (and the own outline's anchors')
  const guides: Guide[] = [];
  const at: [number, number] = [p[0], p[1]];
  const next: { x?: HeldLine; y?: HeldLine } = {};
  const axis = s.centre ? centreX(ctx, p[1]) : undefined;
  for (const a of [0, 1] as const) {
    const lines = [...linesOf(targets, a).map((l) => l.at), ...ownPoints.map((q) => q[a])];
    const h = a === 0 ? held.x : held.y;
    let to: number | undefined;
    if (h !== undefined && Math.abs(h.at - p[a]) <= letGo) to = h.at;
    else if (a === 0 && axis !== undefined && Math.abs(p[0] - axis) <= reach) to = axis;
    else to = nearest(p[a], lines, reach);
    if (to === undefined) continue;
    at[a] = to;
    next[a === 0 ? "x" : "y"] = { at: to, feature: 0 };
    guides.push(
      a === 0
        ? { kind: "line", from: [to, frame[1]], to: [to, frame[1] + frame[3]] }
        : { kind: "line", from: [frame[0], to], to: [frame[0] + frame[2], to] },
    );
  }
  return { at, guides, held: next };
}

/** The handle `p` of the anchor `anchor` snapped: level with it, or plumb, within reach; never onto another shape. */
export function snapHandle(ctx: SnapCtx, anchor: Pt, p: Pt): Snapped {
  if (ctx.off || (!ctx.snapping.shapes && !ctx.snapping.centre)) return { at: p, guides: [] };
  const reach = SNAP_PX / Math.max(ctx.zoom, 1e-6);
  const at: Pt = [
    Math.abs(p[0] - anchor[0]) <= reach ? anchor[0] : p[0],
    Math.abs(p[1] - anchor[1]) <= reach ? anchor[1] : p[1],
  ];
  return at[0] === p[0] && at[1] === p[1]
    ? { at, guides: [] }
    : { at, guides: [{ kind: "line", from: anchor, to: at }] };
}

/** The value of `vs` nearest `v` within `reach`, where there is one. */
function nearest(v: number, vs: readonly number[], reach: number): number | undefined {
  let best: number | undefined;
  for (const c of vs)
    if (Math.abs(c - v) <= reach && (best === undefined || Math.abs(c - v) < Math.abs(best - v))) best = c;
  return best;
}

/** The point `p` snapped, as `snapPoint` snaps it with nothing of its own and nothing held. */
export function snap(p: Pt, ctx: SnapCtx): Snapped {
  const { at, guides } = snapPoint(ctx, p);
  return { at, guides };
}
