// SPDX-License-Identifier: MPL-2.0
// Mirror mode: every edit applied to a shape and its partner across the view's mirror plane, in one step. Partners are
// decided at a gesture's start (`../partners.ts`); nothing is stored in the file. A gesture on an outline is given
// twice (`RingGesture`): on the shape's ring and, through the plane (`../mirror-map.ts`), on the partner's answering
// point, handle or side. A shape that is its own partner takes it at its own answering place; axis points stay on the
// axis. A pair that does not answer point for point still moves, turns, scales, nudges and deletes together; its first
// point-level gesture rewrites the partner as the shape's mirror image, and says so. A shape that is its own partner
// but not symmetric changes alone, and the hint says how to fix it (Shift+M).

import type { Axis } from "../axis";
import { axisMirror } from "../axis";
import {
  movedShapes,
  outlineOf,
  sameShape,
  withOutline,
  type Outline,
  type Pt,
  type ShapeRef,
  type SkinDoc,
} from "../document";
import { extentOf, middleOf } from "../geom";
import { answerPoint, mirrorImage, type Answer, type NoAnswer } from "../mirror-map";
import { answerFrom, linkAnswers, linkOf, linksOf, partnerOf, shortName, viewAxisOf, type Links } from "../partners";
import type { RingPoint } from "../../skin/ring";
import { inLineAgain, isRefused, readRing, writeRing, type EditOut, type Edited, type EditPoint } from "../ring-edit";
import type { Ghost, ToolCtx } from "./tool";

/** The mirror a gesture edits through: the plane and what answers on it, decided at the gesture's start. */
export interface Mirror {
  readonly axis: Axis;
  readonly links: Links;
}

/** The mirror for a tool's event on `doc`: the session's axis on this view, else the view's own; none with mirror
 *  mode off. It reads only what the properties can pass too. */
export function mirrorFor(
  ctx: Pick<ToolCtx, "mirror" | "axis" | "view" | "doc">,
  doc: SkinDoc = ctx.doc,
): Mirror | null {
  if (!ctx.mirror) return null;
  const axis = ctx.axis ?? viewAxisOf(doc, ctx.view).axis;
  return { axis, links: linksOf(doc, ctx.view, axis) };
}

/** The step a point's mirror takes where the point `p` moves by `d`: M(p + d) − M(p). */
export function mirroredStep(axis: Axis, p: Pt, d: Pt): Pt {
  const a = axisMirror(axis, p);
  const b = axisMirror(axis, [p[0] + d[0], p[1] + d[1]]);
  return [b[0] - a[0], b[1] - a[1]];
}

/** A point put on the axis: halfway to its mirror image (exact for a plain reflection, within the keystone's own
 *  curvature otherwise). */
export function ontoAxis(axis: Axis, p: Pt): Pt {
  const q = axisMirror(axis, p);
  return [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
}

/** A shape's partner as a gesture takes it: the partner, how its outline answers, whether it is the shape itself,
 *  and whether it answers point for point. */
export interface PartnerTake {
  readonly ref: ShapeRef;
  readonly answer: Answer | null;
  readonly self: boolean;
  readonly answers: boolean;
}

/** The partner of `shape` under the mirror `m` on `doc`, where it has one. */
export function partnerTake(m: Mirror | null, doc: SkinDoc, shape: ShapeRef, hole = false): PartnerTake | undefined {
  if (m === null) return undefined;
  const link = linkOf(m.links, shape);
  if (link === undefined) return undefined;
  const o = outlineOf(doc, shape, hole ? true : undefined);
  const n = o?.kind === "ring" ? o.ring.length : 4;
  const answer = answerFrom(link, shape, n, hole);
  return {
    ref: partnerOf(link, shape),
    answer,
    self: link.kind === "self",
    answers: linkAnswers(link) && answer !== null,
  };
}

/** A gesture on one outline, on the shape's ring and on its partner's through the answer `a` (indices through `at`);
 *  `null` from `answer` where the partner has nothing to do. */
export interface RingGesture {
  readonly own: (points: readonly EditPoint[]) => EditOut;
  readonly answer: (
    points: readonly EditPoint[],
    a: Answer,
    axis: Axis,
    at: (i: number) => number,
    own: Edited,
    self: boolean,
  ) => EditOut | null;
}

/** What a gesture under the mirror did: the document, the shape's own change, the partner's (and which), what was
 *  said, and the partners to draw as ghosts. */
export interface Applied {
  readonly doc: SkinDoc;
  readonly own: Edited;
  readonly partner?: { readonly ref: ShapeRef; readonly edited: Edited | null };
  readonly said?: string;
  readonly ghosts: readonly Ghost[];
}

/** A ring written back as an outline. */
const ringOutline = (points: readonly EditPoint[]): Outline => ({ kind: "ring", ring: writeRing(points) });

/** The gesture `g` on `shape` (its hole where `hole`) and its partner under `m`; refused where the shape's own
 *  change is. */
export function applyRing(
  base: SkinDoc,
  shape: ShapeRef,
  hole: boolean,
  g: RingGesture,
  m: Mirror | null,
): Applied | { readonly refused: string } {
  const o = outlineOf(base, shape, hole ? true : undefined);
  if (o?.kind !== "ring") return { refused: "this outline has no points to edit" };
  // every gesture's result with its smooth points kept in line (`../ring-edit.ts`'s `inLineAgain`)
  const before = readRing(o.ring);
  const made = g.own(before);
  if (isRefused(made)) return made;
  const own = inLineAgain(before, made);
  const hold = hole ? (true as const) : undefined;
  let doc = withOutline(base, shape, ringOutline(own.points), hold);
  const take = partnerTake(m, base, shape, hole);
  if (m === null) return { doc, own, ghosts: [] };
  // a shape mirror mode finds no partner for: it alone changes, said so
  if (take === undefined) return { doc, own, ghosts: [], said: noPartnerWords(base, shape) };
  if (take.self) {
    if (!take.answers || take.answer === null) {
      // a shape that is not symmetric changes alone, the reason said, its mirror image shown beside it
      const why = linkOf(m.links, shape)?.why ?? null;
      return {
        doc,
        own,
        said: notSelfMirrorWords(base, shape, why),
        ghosts: [{ ref: shape, outline: ringOutline(mirrorImage(own.points, m.axis)) }],
      };
    }
    const answered = g.answer(own.points, take.answer, m.axis, (i) => own.map[i] ?? -1, own, true);
    if (answered === null || isRefused(answered))
      return { doc, own, partner: { ref: shape, edited: null }, ghosts: [] };
    const both = inLineAgain(own.points, answered);
    const out: Outline = ringOutline(both.points);
    doc = withOutline(base, shape, out, hold);
    const joined: Edited = {
      points: both.points,
      map: own.map.map((k) => (k < 0 ? -1 : (both.map[k] ?? -1))),
      added: [...own.added.map((k) => both.map[k] ?? -1).filter((k) => k >= 0), ...both.added],
      unrounded: [...own.unrounded],
    };
    return { doc, own: joined, partner: { ref: shape, edited: null }, ghosts: [] };
  }
  const po = outlineOf(doc, take.ref, hold);
  if (po?.kind !== "ring") return { doc, own, ghosts: [] };
  if (!take.answers || take.answer === null) {
    // a pair that does not answer: the partner written as the shape's mirror image
    const image = ringOutline(mirrorImage(own.points, m.axis));
    doc = withOutline(doc, take.ref, image, hold);
    return {
      doc,
      own,
      partner: { ref: take.ref, edited: null },
      said: `${shortName(doc, take.ref)} written as ${shortName(doc, shape)}'s mirror image`,
      ghosts: [{ ref: take.ref, outline: image }],
    };
  }
  const was = readRing(po.ring);
  const answered = g.answer(was, take.answer, m.axis, (i) => i, own, false);
  if (answered === null || isRefused(answered))
    return { doc, own, partner: { ref: take.ref, edited: null }, ghosts: [] };
  const theirs = inLineAgain(was, answered);
  const out = ringOutline(theirs.points);
  doc = withOutline(doc, take.ref, out, hold);
  return { doc, own, partner: { ref: take.ref, edited: theirs }, ghosts: [{ ref: take.ref, outline: out }] };
}

/** What mirror mode says where a shape that is its own partner is not symmetric ("0 is not symmetric (2.3 px off at
 *  point 3): its other side won't follow · Shift+M: make it symmetric"). */
export function notSelfMirrorWords(doc: SkinDoc, shape: ShapeRef, why: NoAnswer | null): string {
  const at = why !== null && why.why === "off" && why.at >= 0 ? ` at point ${String(why.at + 1)}` : "";
  const off = why !== null && why.why === "off" ? ` (${why.px.toFixed(1)} px off${at})` : "";
  const name = shortName(doc, shape);
  return `${name} is not symmetric${off}: its other side won't follow · Shift+M: make it symmetric`;
}

export function noPartnerWords(doc: SkinDoc, shape: ShapeRef): string {
  return `${shortName(doc, shape)} has no mirror partner`;
}

/** The shapes `refs` moved by `by` and their partners: a partner by the mirrored step, a shape that is its own
 *  partner along the axis only. */
export function moveBoth(
  base: SkinDoc,
  refs: readonly ShapeRef[],
  by: Pt,
  m: Mirror | null,
): { readonly doc: SkinDoc; readonly partners: readonly ShapeRef[]; readonly said?: string } {
  if (m === null) return { doc: movedShapes(base, refs, by), partners: [] };
  let doc = base;
  const partners: ShapeRef[] = [];
  let slid: ShapeRef | undefined;
  let alone: ShapeRef | undefined;
  for (const ref of refs) {
    const take = partnerTake(m, base, ref);
    if (take === undefined && ref.kind !== "frame") alone = ref;
    const o = outlineOf(base, ref);
    const mid = o === undefined ? undefined : middleOf(extentOf(o));
    if (take?.self === true && mid !== undefined) {
      // along the axis only: the middle's step put back onto it
      const to = ontoAxis(m.axis, [mid[0] + by[0], mid[1] + by[1]]);
      const from = ontoAxis(m.axis, mid);
      doc = movedShapes(doc, [ref], [to[0] - from[0], to[1] - from[1]]);
      slid = ref;
      continue;
    }
    doc = movedShapes(doc, [ref], by);
    if (take === undefined || mid === undefined || refs.some((r) => sameShape(r, take.ref))) continue;
    if (partners.some((p) => sameShape(p, take.ref))) continue;
    doc = movedShapes(doc, [take.ref], mirroredStep(m.axis, mid, by));
    partners.push(take.ref);
  }
  if (slid !== undefined)
    return { doc, partners, said: `${shortName(base, slid)} stays on the axis; turn Mirror off to move it` };
  return alone !== undefined && refs.length === 1
    ? { doc, partners, said: noPartnerWords(base, alone) }
    : { doc, partners };
}

/** An edit made outside the canvas (a properties field, the Advanced JSON) written with its partner by the canvas's
 *  rules: `ring` the new ring, `map` where each point went (−1: deleted). An answering partner gets changed and
 *  added points' images and loses deleted ones' answers; a structural change rewrites it as the shape's mirror
 *  image. A partner that does not answer is rewritten as the image, and it is said. */
export function mirrorEdit(
  base: SkinDoc,
  shape: ShapeRef,
  hole: boolean,
  ring: readonly RingPoint[],
  map: readonly number[],
  m: Mirror | null,
): { readonly doc: SkinDoc; readonly partner?: ShapeRef; readonly said?: string; readonly ghosts: readonly Ghost[] } {
  const hold = hole ? (true as const) : undefined;
  const o = outlineOf(base, shape, hold);
  const was = o?.kind === "ring" ? readRing(o.ring) : [];
  const now = readRing(ring);
  let doc = withOutline(base, shape, { kind: "ring", ring: [...ring] }, hold);
  const take = partnerTake(m, base, shape, hole);
  if (take === undefined || m === null) return { doc, ghosts: [] };
  // the points the edit changed (by their new index), and those it deleted (by their old one)
  const changed = new Set<number>(now.map((_, j) => j));
  was.forEach((p, i) => {
    const j = map[i] ?? -1;
    const q = j < 0 ? undefined : now[j];
    if (q !== undefined && JSON.stringify(q) === JSON.stringify(p)) changed.delete(j);
  });
  const gone = was.map((_, i) => i).filter((i) => (map[i] ?? -1) < 0);
  const added = now.length - (was.length - gone.length);
  const image = (p: EditPoint, reversed: boolean): EditPoint => {
    const [q] = mirrorImage([p], m.axis);
    return q === undefined ? p : reversed ? { ...q, in: q.out, out: q.in } : q;
  };
  if (take.self) {
    if (!take.answers || take.answer === null || added !== 0 || gone.length > 0)
      return { doc, partner: shape, ghosts: [] };
    const a = take.answer;
    const out = now.slice();
    for (const j of changed) {
      const i = map.indexOf(j);
      const k = i < 0 ? -1 : (map[answerPoint(a, i, was.length)] ?? -1);
      const p = now[j];
      if (k < 0 || k === j || changed.has(k) || p === undefined) continue;
      out[k] = image(p, true);
    }
    doc = withOutline(base, shape, { kind: "ring", ring: writeRing(out) }, hold);
    return { doc, partner: shape, ghosts: [] };
  }
  const po = outlineOf(doc, take.ref, hold);
  if (po?.kind !== "ring") return { doc, ghosts: [] };
  const written = (points: readonly EditPoint[], said?: string) => {
    const outline: Outline = { kind: "ring", ring: writeRing(points) };
    doc = withOutline(doc, take.ref, outline, hold);
    return { doc, partner: take.ref, ...(said === undefined ? {} : { said }), ghosts: [{ ref: take.ref, outline }] };
  };
  if (!take.answers || take.answer === null)
    return written(
      mirrorImage(now, m.axis),
      `${shortName(doc, take.ref)} written as ${shortName(doc, shape)}'s mirror image`,
    );
  const a = take.answer;
  const theirs = readRing(po.ring);
  if (added > 0) {
    // points added: the partner rewritten as the shape's image, its points in the answer's order
    const n = now.length;
    const out = Array.from({ length: n }, (_, k) => {
      const i = a.reversed ? (((a.c - k) % n) + n) % n : (((k - a.c) % n) + n) % n;
      const p = now[i] ?? now[0];
      return p === undefined ? theirs[0] : image(p, a.reversed);
    }).filter((p): p is EditPoint => p !== undefined);
    return written(out);
  }
  let out = theirs.slice();
  for (const j of changed) {
    const i = map.indexOf(j);
    const p = now[j];
    if (i < 0 || p === undefined) continue;
    out[answerPoint(a, i, was.length)] = image(p, a.reversed);
  }
  const drop = new Set(gone.map((i) => answerPoint(a, i, was.length)));
  out = out.filter((_, k) => !drop.has(k));
  return written(out);
}
