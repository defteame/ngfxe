// SPDX-License-Identifier: MPL-2.0
// Who answers whom in mirror mode, found from the outlines and the face's key names at each gesture's start (nothing
// stored). The plane (`viewAxisOf`): the fit's mirror frame (`./axis.ts`), else the named keys' box middles, else
// upright through one pair, the middle column or the frame's middle. Partners (`linksOf`): named key pairs
// (`./pairs.ts`), middle keys as their own partners, caps by their keys, then other shapes by geometry. How they answer
// (`./mirror-map.ts`): rings point for point within a pixel, boxes by their middles; a pair that does not answer still
// moves together, and why is kept to be said.

import { axisUpright, frameOf, frameWords, uprightThrough, viewFrameOf, type Axis, type Frame, type Pt } from "./axis";
import {
  capKeysOf,
  nameOf,
  outlineOf,
  sameShape,
  shapesOf,
  viewAt,
  type Outline,
  type ShapeKind,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "./document";
import { dist, extentOf, middleOf } from "./geom";
import { answers, LINK_PX, matchPair, matchSelf, mirrored, type Answer, type NoAnswer } from "./mirror-map";
import { CENTRE, PAIRS, partner } from "./pairs";
import { readRing } from "./ring-edit";

/** A view's plane as it opens: the axis, how it was found (the mirror chip's words), and the fit's frame where found
 *  as one. */
export interface ViewAxis {
  readonly axis: Axis;
  readonly words: string;
  readonly frame?: Frame;
}

/** The middle of a shape's outline's extent. */
function boxMiddle(doc: SkinDoc, ref: ShapeRef): Pt | undefined {
  const o = outlineOf(doc, ref);
  return o === undefined ? undefined : middleOf(extentOf(o));
}

/** The view's keys by the face's names, the first of each name. */
export function keysByName(doc: SkinDoc, view: ViewRef): Map<string, ShapeRef> {
  const out = new Map<string, ShapeRef>();
  for (const s of shapesOf(doc, view)) {
    if (s.kind !== "key") continue;
    const name = nameOf(doc, s);
    if (name !== undefined && !out.has(name)) out.set(name, s);
  }
  return out;
}

/** The view's plane. */
export function viewAxisOf(doc: SkinDoc, view: ViewRef): ViewAxis {
  const v = viewAt(doc, view);
  const fit = viewFrameOf(v);
  if (fit !== undefined) return { axis: fit.axis, words: frameWords(fit), frame: fit };
  const keys = keysByName(doc, view);
  const at = (name: string) => {
    const r = keys.get(name);
    return r === undefined ? undefined : boxMiddle(doc, r);
  };
  const pairs: (readonly [Pt, Pt])[] = [];
  for (const [a, b] of PAIRS) {
    const [ma, mb] = [at(a), at(b)];
    if (ma !== undefined && mb !== undefined) pairs.push([ma, mb]);
  }
  const centres = CENTRE.flatMap((k) => {
    const m = at(k);
    return m === undefined ? [] : [m];
  });
  const boxed = frameOf(pairs, centres);
  if (boxed !== undefined) return { axis: boxed.axis, words: frameWords(boxed), frame: boxed };
  const [one] = pairs;
  if (one !== undefined) {
    return {
      axis: axisUpright((one[0][0] + one[1][0]) / 2, 0),
      words: "upright through the one pair's middle",
    };
  }
  if (centres.length > 0) {
    return { axis: axisUpright(uprightThrough(centres).at[0], 0), words: "upright through the middle column's keys" };
  }
  const f = v?.frame ?? [0, 0, 0, 0];
  return { axis: axisUpright(f[0] + f[2] / 2, 0), words: "upright through the frame's middle" };
}

/** Where the axis crosses the height `y`: its `x` there. */
export function axisXAt(axis: Axis, y: number): number {
  const [dx, dy] = axis.dir;
  return Math.abs(dy) < 1e-12 ? axis.at[0] : axis.at[0] + ((y - axis.at[1]) * dx) / dy;
}

/** The view's centre line at its frame's middle height, its `x`. */
export function centreLineOf(doc: SkinDoc, view: ViewRef): number {
  const f = viewAt(doc, view)?.frame ?? [0, 0, 0, 0];
  return axisXAt(viewAxisOf(doc, view).axis, f[1] + f[3] / 2);
}

/** Two shapes that mirror each other (`a` the face's left one where named), named or found by geometry, and how
 *  their outlines answer; null where they do not, with `why`. */
export interface PairLink {
  readonly kind: "pair";
  readonly a: ShapeRef;
  readonly b: ShapeRef;
  readonly named: boolean;
  readonly box: boolean;
  readonly own: Answer | null;
  readonly hole: Answer | null;
  readonly why: NoAnswer | null;
}

/** A shape that is its own partner and how its outline answers itself; null where it does not, with `why`. */
export interface SelfLink {
  readonly kind: "self";
  readonly shape: ShapeRef;
  readonly named: boolean;
  readonly box: boolean;
  readonly own: Answer | null;
  readonly hole: Answer | null;
  readonly why: NoAnswer | null;
}

export type Link = PairLink | SelfLink;

/** What answers on a view: its pairs and the shapes that are their own partners. */
export interface Links {
  readonly pairs: readonly PairLink[];
  readonly selves: readonly SelfLink[];
}

/** How two outlines answer: rings point for point; boxes as boxes; a ring and a box not at all. */
function matched(a: Outline, b: Outline, axis: Axis): Answer | NoAnswer {
  if (a.kind === "box" && b.kind === "box") {
    const m = mirrored(axis, middleOf(extentOf(a)));
    const o = middleOf(extentOf(b));
    const off = dist(m, o);
    return off <= LINK_PX ? { c: 0, reversed: false, off } : { why: "off", at: -1, px: off };
  }
  if (a.kind === "ring" && b.kind === "ring") return matchPair(readRing(a.ring), readRing(b.ring), axis);
  return { why: "count", a: a.kind === "ring" ? a.ring.length : 4, b: b.kind === "ring" ? b.ring.length : 4 };
}

/** How an outline answers itself: a ring in reverse; a box as a box, its middle on the axis. */
function matchedSelf(a: Outline, axis: Axis): Answer | NoAnswer {
  if (a.kind === "ring") return matchSelf(readRing(a.ring), axis);
  const m = middleOf(extentOf(a));
  const q = mirrored(axis, m);
  const off = dist(m, q);
  return off <= LINK_PX ? { c: 0, reversed: true, off } : { why: "off", at: -1, px: off };
}

/** Two shapes linked as a pair: how their outlines (and a cap's holes) answer, or why not. */
function pairOf(doc: SkinDoc, axis: Axis, a: ShapeRef, b: ShapeRef, named: boolean): PairLink {
  const [oa, ob] = [outlineOf(doc, a), outlineOf(doc, b)];
  const box = oa?.kind === "box";
  if (oa === undefined || ob === undefined)
    return { kind: "pair", a, b, named, box, own: null, hole: null, why: { why: "count", a: 0, b: 0 } };
  const own = matched(oa, ob, axis);
  if (!answers(own)) return { kind: "pair", a, b, named, box, own: null, hole: null, why: own };
  const [ha, hb] = [outlineOf(doc, a, true), outlineOf(doc, b, true)];
  if (a.kind !== "cap" || ha === undefined || hb === undefined)
    return { kind: "pair", a, b, named, box, own, hole: null, why: null };
  const hole = matched(ha, hb, axis);
  return answers(hole)
    ? { kind: "pair", a, b, named, box, own, hole, why: null }
    : { kind: "pair", a, b, named, box, own, hole: null, why: hole };
}

/** A shape linked to itself: how its outline (and a cap's hole) answers itself mirrored, or why not. */
function selfOf(doc: SkinDoc, axis: Axis, shape: ShapeRef, named: boolean): SelfLink {
  const o = outlineOf(doc, shape);
  const box = o?.kind === "box";
  if (o === undefined)
    return { kind: "self", shape, named, box, own: null, hole: null, why: { why: "count", a: 0, b: 0 } };
  const own = matchedSelf(o, axis);
  if (!answers(own)) return { kind: "self", shape, named, box, own: null, hole: null, why: own };
  const h = outlineOf(doc, shape, true);
  if (shape.kind !== "cap" || h === undefined) return { kind: "self", shape, named, box, own, hole: null, why: null };
  const hole = matchedSelf(h, axis);
  return answers(hole)
    ? { kind: "self", shape, named, box, own, hole, why: null }
    : { kind: "self", shape, named, box, own, hole: null, why: hole };
}

/** The kinds whose shapes link by their geometry alone. */
const BY_GEOMETRY: readonly ShapeKind[] = ["key", "light", "hole", "move", "screen"];

/** What answers on the view, on the axis `axis`. */
export function linksOf(doc: SkinDoc, view: ViewRef, axis: Axis): Links {
  const pairs: PairLink[] = [];
  const selves: SelfLink[] = [];
  const used: ShapeRef[] = [];
  const take = (...r: ShapeRef[]) => used.push(...r);
  const free = (r: ShapeRef) => !used.some((u) => sameShape(u, r));
  // the named key pairs, and the middle column's keys
  const keys = keysByName(doc, view);
  for (const [l, r] of PAIRS) {
    const [a, b] = [keys.get(l), keys.get(r)];
    if (a === undefined || b === undefined) continue;
    pairs.push(pairOf(doc, axis, a, b, true));
    take(a, b);
  }
  for (const k of CENTRE) {
    const r = keys.get(k);
    if (r === undefined) continue;
    selves.push(selfOf(doc, axis, r, true));
    take(r);
  }
  // the caps by their keys: a pair whose keys are each other's partners, a cap of its own keys' partners
  const caps = shapesOf(doc, view).filter((s) => s.kind === "cap");
  const sorted = (c: ShapeRef) => [...capKeysOf(doc, c)].sort();
  for (const c of caps) {
    if (!free(c)) continue;
    const mine = sorted(c);
    const theirs = mine.map((k) => partner(k) ?? k).sort();
    if (mine.length > 0 && mine.every((k, i) => k === theirs[i])) {
      selves.push(selfOf(doc, axis, c, true));
      take(c);
      continue;
    }
    const other = caps.find((d) => free(d) && !sameShape(d, c) && sorted(d).join("\n") === theirs.join("\n"));
    if (other === undefined) continue;
    pairs.push(pairOf(doc, axis, c, other, true));
    take(c, other);
  }
  // the rest by their geometry: a shape its own mirror image, then two of one kind that mirror each other
  const rest = shapesOf(doc, view).filter((s) => free(s) && BY_GEOMETRY.includes(s.kind));
  for (const s of rest) {
    const o = outlineOf(doc, s);
    if (o !== undefined && answers(matchedSelf(o, axis))) {
      selves.push(selfOf(doc, axis, s, false));
      take(s);
    }
  }
  for (const s of rest) {
    if (!free(s)) continue;
    const o = outlineOf(doc, s);
    if (o === undefined) continue;
    let best: { ref: ShapeRef; off: number } | undefined;
    for (const t of rest) {
      if (!free(t) || sameShape(t, s) || t.kind !== s.kind) continue;
      const p = outlineOf(doc, t);
      const m = p === undefined ? undefined : matched(o, p, axis);
      if (m !== undefined && answers(m) && (best === undefined || m.off < best.off)) best = { ref: t, off: m.off };
    }
    if (best === undefined) continue;
    pairs.push(pairOf(doc, axis, s, best.ref, false));
    take(s, best.ref);
  }
  return { pairs, selves };
}

/** The link the shape `ref` is in, where it is in one. */
export function linkOf(links: Links, ref: ShapeRef): Link | undefined {
  return (
    links.pairs.find((p) => sameShape(p.a, ref) || sameShape(p.b, ref)) ??
    links.selves.find((s) => sameShape(s.shape, ref))
  );
}

/** A pair's other shape than `ref`; a shape that is its own partner's, itself. */
export function partnerOf(link: Link, ref: ShapeRef): ShapeRef {
  if (link.kind === "self") return link.shape;
  return sameShape(link.a, ref) ? link.b : link.a;
}

/** Whether a link answers point for point (or box for box). */
export function linkAnswers(link: Link): boolean {
  return link.why === null && link.own !== null;
}

/** How the outline of `ref` answers its partner's, seen from `ref`'s side (from `b`, the inverse); `n` its point
 *  count. */
export function answerFrom(link: Link, ref: ShapeRef, n: number, hole = false): Answer | null {
  const m = hole ? link.hole : link.own;
  if (m === null || link.kind === "self" || sameShape(link.a, ref) || m.reversed) return m;
  return { ...m, c: n === 0 ? 0 : (n - m.c) % n };
}

/** A shape's short name in mirror mode's words: a key's own name ("4"), else its kind and its name ("light keypad"),
 *  or its kind alone ("cap", "hole"). */
export function shortName(doc: SkinDoc, ref: ShapeRef): string {
  const name = nameOf(doc, ref);
  if (ref.kind === "key") return name ?? "a key";
  if (ref.kind === "cap") return name === undefined ? "a cap" : `cap ${name.split("_").join(" and ")}`;
  return name === undefined ? ref.kind : `${ref.kind} ${name}`;
}

/** Why a pair does not answer, in the hint's words ("6 has 9 points, 4 has 8", "6 is 2.3 px off 4's mirror image at
 *  point 3"). */
export function noAnswerWords(why: NoAnswer, master: string, other: string): string {
  if (why.why === "count") return `${other} has ${String(why.b)} points, ${master} has ${String(why.a)}`;
  const px = why.px.toFixed(1);
  return why.at < 0
    ? `${other} is ${px} px off ${master}'s mirror image`
    : `${other} is ${px} px off ${master}'s mirror image at point ${String(why.at + 1)}`;
}
