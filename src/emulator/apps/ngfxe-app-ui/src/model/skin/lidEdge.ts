// SPDX-License-Identifier: MPL-2.0
// Where a hand takes the lid of a phone that opens: a skin's picture has the place on the case (`Place`'s `move`), a
// strip along one of its edges, and the page takes the whole edge there, from the strip's outer half out past the case
// as far as a target is tall. A finger that misses a key beside it is not to open the phone: no part of the edge is
// nearer to a key than `KEEP`, and where that leaves too little of the case, the edge begins outside it. Its sign, the
// handle and the words beside it (`../../features/phone/stage/LidEdge.tsx`), stands beside the strip, on an edge that
// runs down at the middle of the phone (`./edgePills.ts`), and always answers.

import { caseBox, shapeBox, type Box, type PillGround, type Scene, type Shape } from "./scene";

/** The edge of the case that a place lies at. */
export type Side = "top" | "right" | "bottom" | "left";

type Point = [number, number];

/** What answers: a box, and in it the shapes that do. All go the same way round, so two that lie over each other are
 *  one: a path's fill takes the other way round for a hole. */
export interface Zone {
  box: Box;
  shapes: Point[][];
}

/** A place that takes the phone to the pose `to`, lengths of its scene. */
export interface LidEdge {
  to: number;
  side: Side;
  /** All that answers, and of it the sign alone. */
  whole: Zone;
  sign: Zone;
  /** Its handle's box: the button beside the case (`./edgePills.ts`), else as large a one at the middle of the strip;
   *  `on`: what it stands on. */
  handle: Box;
  on: PillGround;
  /** In how many lines what it does stands beside the handle in words, 0: not at all. */
  lines: 0 | 1 | 2;
}

/** Where the words stand beside a handle: `told`, for the edges to these positions, `free`: what the stage has beside the
 *  scene at each side, CSS pixels. */
export interface Words {
  told: (to: number) => boolean;
  free: number;
}

/** How far past the case the edge answers, CSS pixels: a target's height. */
const REACH = 44;
/** How far every key is from it, CSS pixels. */
const KEEP = 20;
/** The least of the case that it takes, CSS pixels: with less it begins outside. */
const LEAST = 8;
/** How finely it follows the case and the keys, CSS pixels. */
const STEP = 4;
/** The handle where the scene has no button for it, CSS pixels: how long and how thick it is, and how far off the case.
 */
const HANDLE = { long: 40, thick: 22, off: 2 } as const;
/** What the handle and its words take from its foot at the case out, in one line and in two, CSS pixels. */
const ONE_LINE = 76;
const TWO_LINES = 58;
/** What a finger has beyond the handle's ends, CSS pixels. */
const TOUCH = 10;
/** What the case rounds off at an edge's ends, a share of its shorter side. */
const ROUND = 0.025;

/** A shape's corners; of a round one, those of its box. */
function corners(s: Shape): Point[] {
  if ("polygon" in s) return s.polygon;
  const { x, y, w, h } = shapeBox(s);
  return [
    [x, y],
    [x + w, y],
    [x + w, y + h],
    [x, y + h],
  ];
}

/** The side of the case that a strip lies at: of the two along it, the nearer. */
export function sideOf(b: Box, body: Box): Side {
  const before = b.w > b.h ? b.y - body.y : b.x - body.x;
  const after = b.w > b.h ? body.y + body.h - b.y - b.h : body.x + body.w - b.x - b.w;
  return b.w > b.h ? (before < after ? "top" : "bottom") : before < after ? "left" : "right";
}

/** A box as an edge has it: from where to where along it, and how far out its near and its far side are. */
interface Span {
  from: number;
  to: number;
  near: number;
  far: number;
}

/** The way an edge of the case lies: a point of the scene as how far along it and how far out, the same back, and a
 *  box. */
function wayOf(side: Side) {
  const level = side === "top" || side === "bottom";
  const out = side === "right" || side === "bottom" ? 1 : -1;
  return {
    there: ([x, y]: Point): Point => (level ? [x, out * y] : [y, out * x]),
    back: ([a, o]: Point): Point => (level ? [a, out * o] : [out * o, a]),
    span: ({ x, y, w, h }: Box): Span => {
      const [from, long, o, deep] = level ? [x, w, y, h] : [y, h, x, w];
      return { from, to: from + long, near: out > 0 ? o : -o - deep, far: out > 0 ? o + deep : -o };
    },
  };
}

/** How far out a polygon is at `a` along the edge: its near side there, and its far one. */
function outAt(polygon: readonly Point[], a: number): Point {
  const at = polygon.flatMap(([a0, o0], i) => {
    const [a1, o1] = polygon[(i + 1) % polygon.length] ?? [a0, o0];
    if (a < Math.min(a0, a1) || a > Math.max(a0, a1)) return [];
    return a0 === a1 ? [o0, o1] : [o0 + ((o1 - o0) * (a - a0)) / (a1 - a0)];
  });
  return [Math.min(...at), Math.max(...at)];
}

/** One polygon for each run of `slices` that meet: along their near sides, and back along their far ones. */
function joined(slices: readonly Span[]): Point[][] {
  const runs: Span[][] = [];
  for (const s of slices) {
    const run = runs.at(-1);
    if (run?.at(-1)?.to === s.from) run.push(s);
    else runs.push([s]);
  }
  return runs.map((run) => [
    ...run.flatMap((s): Point[] => [
      [s.from, s.near],
      [s.to, s.near],
    ]),
    ...[...run].reverse().flatMap((s): Point[] => [
      [s.to, s.far],
      [s.from, s.far],
    ]),
  ]);
}

/** How far out begins what is clear of the keys on the picture between two places along the edge, and how far out it ends
 *  before those of another picture beside this one. */
function between(keys: readonly Span[], own: Span, from: number, to: number): Point {
  const beside = keys.filter((k) => k.from < to + KEEP && k.to > from - KEEP);
  return [
    Math.max(...beside.filter((k) => k.near < own.far).map((k) => k.far + KEEP)),
    Math.min(...beside.filter((k) => k.near >= own.far).map((k) => k.near - KEEP)),
  ];
}

/** What answers of the case's edge from `body.from` to `body.to`, `strip` the place on it, clear of `keys`. */
function clearOf(keys: readonly Span[], strip: readonly Point[], own: Span, body: Span, round: number): Span[] {
  const [low, high] = [own.from + 1, own.to - 1];
  // the case's edge: the strip's, and beyond its ends on to where the case is rounded off
  const rim = (a: number) => {
    const end = Math.min(Math.max(a, low), high);
    const corner = a < low ? body.from : body.to;
    const at = outAt(strip, end)[1];
    return a === end || corner === end ? at : at + ((own.far - round - at) * (a - end)) / (corner - end);
  };
  const half = (a: number) => (a < low || a > high ? rim(a) : (outAt(strip, a)[0] + rim(a)) / 2);
  const n = Math.ceil((body.to - body.from) / STEP);
  const at = (i: number) => (i === n ? body.to : body.from + i * STEP);
  return Array.from({ length: n }, (_, i) => {
    const [from, to] = [at(i), at(i + 1)];
    const [clear, end] = between(keys, own, from, to);
    const edge = Math.max(rim(from), rim(to));
    const near = Math.max(half(from), half(to), clear);
    return { from, to, near: near > edge - LEAST ? Math.max(near, edge) : near, far: Math.min(own.far + REACH, end) };
  }).filter((s) => s.near < s.far);
}

/** The edges of the lid in a scene, one for each move that its pictures place; `words`, where they may stand beside the
 *  handles. */
export function lidEdges(scene: Pick<Scene, "items" | "w">, words: Words | null = null): LidEdge[] {
  // a key as it is taken, and where its button stands beside the case, also as it is on the picture
  const keys = scene.items.flatMap((item) =>
    item.places.flatMap((p) =>
      "key" in p ? [shapeBox(p.shape), ...(p.pill === undefined ? [] : [p.pill.own, p.pill.box])] : [],
    ),
  );
  return scene.items.flatMap((item) =>
    item.places.flatMap((p) => {
      if (!("move" in p)) return [];
      const body = caseBox(item);
      const box = shapeBox(p.shape);
      const side = sideOf(box, body);
      const { there, back, span } = wayOf(side);
      const own = span(box);
      const zone = (slices: Span[][]): Zone => {
        const shapes = slices.flatMap(joined).map((s) => s.map(back));
        return { box: shapeBox({ polygon: shapes.flat() }), shapes };
      };
      const mid = (own.from + own.to) / 2;
      const { thick, off } = HANDLE;
      const handle =
        p.pill?.box ??
        shapeBox({
          polygon: [back([mid - HANDLE.long / 2, own.far + off]), back([mid + HANDLE.long / 2, own.far + off + thick])],
        });
      const spans = keys.map(span);
      const hand = span(handle);
      // the words stand out from the case, or on beside a handle that lies along it
      const level = side === "top" || side === "bottom";
      const beside = (words?.free ?? 0) + (side === "left" ? handle.x + handle.w : scene.w - handle.x);
      const on = p.pill?.on ?? "page";
      // on the case there is no room for them
      const lines =
        on !== "page" || words?.told(p.move) !== true
          ? 0
          : level || beside >= ONE_LINE
            ? 1
            : beside >= TWO_LINES
              ? 2
              : 0;
      const long = lines === 0 ? 0 : lines === 1 ? ONE_LINE : TWO_LINES;
      const [from, to] = [hand.from - TOUCH, hand.to + TOUCH + (level ? Math.max(0, long - thick) : 0)];
      // clear of the keys too beside a small phone, but the outer half of the handle is always the lid's
      const near = Math.max(hand.near, Math.min(between(spans, own, from, to)[0], (hand.near + hand.far) / 2));
      const sign = [{ from, to, near, far: hand.near + (level ? REACH : Math.max(REACH, long)) }];
      const edge = clearOf(spans, corners(p.shape).map(there), own, span(body), ROUND * Math.min(body.w, body.h));
      return [{ to: p.move, side, whole: zone([edge, sign]), sign: zone([sign]), handle, on, lines }];
    }),
  );
}
