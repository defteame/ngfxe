// SPDX-License-Identifier: MPL-2.0
// The keys of a phone's edge, and its lid, as buttons of the page's own. Seen from the front such a key is a few pixels of the rim: a
// person looks for it and finds none. So on every phone, its picture's and the drawn one's, whose edge keys are blank
// bumps, the page sets a button beside each of them, by the
// case's own edge at the key's place, the two halves of a volume rocker on one. A key that its picture shows from the
// front, round or squarish, is a key of the picture (`isSliver`). The lid of a phone that opens has one more, beside the
// edge that a hand lifts (`./lidEdge.ts`).
//
// The scene is what the page lays out by: with the buttons in its box and in their keys' shapes, what floats beside the
// phone, a mouse and a finger all count them. A phone's size does not: at a crisp size it is as large as without them.
// Where the stage has less room beside it than they take, they are thinner, down to their sign and a little less, and a
// pointer has as much of them, over the rim; over a phone that reaches nearly to the stage's top there is not even that,
// and it stands lower by the few pixels that are missing. What is still missing then, they stand over the rim.
//
// On a phone's window a phone that is as large as its stage lets it (`fitsBetween`) counts them (`close`): it is as
// large as it can be with itself and every sign beside it whole. The room at a side without a button is the phone's, so
// it stands off the middle where that lets it grow, and a sign beside a rounded part of the case takes the corner there.
// One held sideways there is as large as its display, its keys and those signs let it (`over`): its case runs over the
// stage's edges, at its ends as well as over it and under it, and a sign of such an edge stands on it.
// `features/phone/closeup/EdgePills.tsx` draws them.

import type { Face } from "../../core/types";
import { keyPlaces, type KeyPlace } from "./keys";
import { sideOf } from "./lidEdge";
import {
  caseBox,
  pictureToScene,
  shapeBox,
  shifted,
  standing,
  type Box,
  type Pill,
  type Scene,
  type SceneItem,
} from "./scene";
import { edgeOf, reachIn, type CaseSide, type Silhouette } from "./silhouette";

/** A button, CSS pixels: its length along the case and a rocker's least, how far off the case it stands and its height
 *  there, its sign's height and the least of both, the least gap between two, what a finger has beyond its ends, and how
 *  far out from its foot. */
const PILL = {
  long: 40,
  rocker: 72,
  off: 2,
  thick: 22,
  sign: 14,
  least: 12,
  between: 8,
  touch: 10,
  out: 44,
} as const;

/** What a case has free at both ends of a way that a button stands in, CSS pixels: the button and as much beyond it as
 *  it is off the case. */
export const PILL_ROOM = PILL.off + PILL.thick + PILL.off;

/** How a phone takes the stage: as a crisp size lets it, or all of a phone's window, its case whole (`close`) or, held
 *  sideways, only its display and its keys (`over`). */
export type Takes = "crisp" | "close" | "over";

/** What a phone that takes all of a phone's window (`close`) leaves between itself and the window's edges, CSS pixels. */
export const CLOSE = 6;

/** The same between its display, a key or a sign and an edge that its case runs over (`over`), CSS pixels. */
export const OVER = 3;

/** How much larger than a crisp size it has to be to stand between two (`./scene.ts`'s `betweenFit`). */
export const CLOSE_GAIN = 1.02;

/** The same as `CLOSE` at a side with a button, CSS pixels: its sign, clear of the case and of the edge by four. */
const CLOSE_SIGN = PILL.sign + 8;

/** The least that a phone has over it for a button on its upper edge, where its stage has as much, CSS pixels: a sign,
 *  clear of both. */
const SIGN_ROOM = PILL.sign + 2;

/** Gaps between the buttons of a side that differ by less than this are made even, CSS pixels: a phone's keys stand
 *  where its case let them, and a row of the page's buttons that is nearly even looks like a mistake. */
const NEARLY = 8;

/** The least times as long as wide that a key's outline is where a picture shows the rim it stands on. The built-in
 *  skins' least is 1.71 (the pink 6220's volume rocker), most are 2 to 5; a key on the front is about 1. */
const SLIVER = 1.5;

/** Whether a key's outline, its box `b`, is a rim's sliver. */
export const isSliver = (b: Pick<Box, "w" | "h">): boolean => Math.max(b.w, b.h) >= SLIVER * Math.min(b.w, b.h);

/** The two halves of a volume rocker. */
const ROCKER = ["volup", "voldown"];

const lies = (side: CaseSide) => side === "top";

const around = (a: Box, b: Box): Box => {
  const [x, y] = [Math.min(a.x, b.x), Math.min(a.y, b.y)];
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
};

/** An item's phone itself: its case, and of a drawn one the keys that stand out from it. */
const phoneBox = (item: SceneItem): Box =>
  item.picture === null
    ? item.places.map((p) => p.pill?.own ?? shapeBox(p.shape)).reduce(around, caseBox(item))
    : caseBox(item);

/** How far out a box reaches on a side: the farther, the greater. */
const reachOut = (b: Box, side: CaseSide): number => ({ top: -b.y, left: -b.x, right: b.x + b.w })[side];

/** The side of a view that a key of an edge is on: a phone's back has them the other way round; null in a view that
 *  shows the edge itself. */
function sideIn(view: SceneItem["side"], edge: Extract<KeyPlace, { on: "edge" }>["side"]): CaseSide | null {
  if (view === "front" || lies(edge)) return view === "front" || view === "back" ? edge : null;
  return view === "back" ? (edge === "left" ? "right" : "left") : null;
}

/** Where along an edge its buttons have their middles, `at` their keys' and `long` their lengths, in order: at their
 *  keys, those too near each other spread about the middle of their group, gaps nearly the same made the same. */
export function along(at: readonly number[], long: readonly number[]): number[] {
  // less what the buttons before it take at the closest: no two are to be the wrong way round
  let taken = 0;
  const before = long.map((l, i) => {
    if (i > 0) taken += ((long[i - 1] ?? 0) + l) / 2 + PILL.between;
    return taken;
  });
  let groups = at.map((a, i) => ({ n: 1, sum: a - (before[i] ?? 0) }));
  for (;;) {
    const i = groups.findIndex((g, j) => {
      const next = groups[j + 1];
      return next !== undefined && next.sum / next.n < g.sum / g.n - 0.01;
    });
    const [a, b] = [groups[i], groups[i + 1]];
    if (a === undefined || b === undefined) break;
    groups = [...groups.slice(0, i), { n: a.n + b.n, sum: a.sum + b.sum }, ...groups.slice(i + 2)];
  }
  return evened(groups.flatMap((g) => Array.from({ length: g.n }, () => g.sum / g.n))).map(
    (q, i) => q + (before[i] ?? 0),
  );
}

/** Every run of three or more whose steps are nearly the same, as long as it can be, made even between its own first
 *  and last. */
function evened(at: readonly number[]): number[] {
  const out = [...at];
  const step = (i: number) => (at[i + 1] ?? 0) - (at[i] ?? 0);
  for (let from = 0; from < at.length - 2;) {
    let [last, least, most] = [from + 1, step(from), step(from)];
    while (last < at.length - 1) {
      const [a, b] = [Math.min(least, step(last)), Math.max(most, step(last))];
      if (b - a >= NEARLY) break;
      [last, least, most] = [last + 1, a, b];
    }
    const [first, end] = [at[from] ?? 0, at[last] ?? 0];
    for (let i = from + 1; i < last; i++) out[i] = first + ((end - first) * (i - from)) / (last - from);
    from = last;
  }
  return out;
}

/** A box along an edge: `at` its middle, `long` its length, from `line` out to `out`. */
function boxAt(side: CaseSide, at: number, long: number, line: number, out: number): Box {
  const from = at - long / 2;
  return {
    top: { x: from, y: -out, w: long, h: out - line },
    left: { x: -out, y: from, w: out - line, h: long },
    right: { x: line, y: from, w: out - line, h: long },
  }[side];
}

/** The outermost of the case on a side between two places along it, in the scene: off the picture where it was read,
 *  else the whole case's. */
function caseAt(item: SceneItem, s: Silhouette | null, side: CaseSide, from: number, to: number): number {
  const whole = reachOut(phoneBox(item), side);
  if (s === null || item.picture === null) return whole;
  const [x0, y0, x1, y1] = item.picture.src;
  const { x, y, w, h } = item.body;
  const [kx, ky] = [(x1 - x0) / w, (y1 - y0) / h];
  const [zero, k] = lies(side) ? [x0 - x * kx, kx] : [y0 - y * ky, ky];
  const at = edgeOf(s, side, zero + from * k, zero + to * k);
  if (at === null) return whole;
  return lies(side) ? -(y + (at - y0) / ky) : side === "left" ? -(x + (at - x0) / kx) : x + (at - x0) / kx;
}

/** One button: its places among the item's in order along the edge (a rocker's two keys, else one key or the lid), and
 *  where they are on the picture. */
interface Unit {
  readonly side: CaseSide;
  readonly parts: readonly { readonly place: number; readonly own: Box; readonly name: string }[];
  readonly at: number;
  readonly long: number;
}

/** The buttons of an item, in order along each edge. */
function unitsOf(item: SceneItem, face: Pick<Face, "names">, places: readonly (KeyPlace | null)[]): Unit[] {
  const all = item.places.flatMap((p, place) => {
    const own = shapeBox(p.shape);
    if ("move" in p) {
      const side = sideOf(own, caseBox(item));
      return side === "bottom" ? [] : [{ place, side, own, name: "" }];
    }
    const at = places[p.key];
    const side = at?.on === "edge" ? sideIn(item.side, at.side) : null;
    return side === null || !isSliver(own) ? [] : [{ place, side, own, name: face.names[p.key] ?? "" }];
  });
  return (["left", "top", "right"] as const).flatMap((side) => {
    const [from, long] = lies(side) ? (["x", "w"] as const) : (["y", "h"] as const);
    const mid = (b: Box) => b[from] + b[long] / 2;
    const here = all.filter((k) => k.side === side).sort((a, b) => mid(a.own) - mid(b.own));
    const rocks = (k: (typeof here)[number] | undefined) => ROCKER.includes(k?.name ?? "");
    const units: Unit[] = [];
    for (let i = 0; i < here.length; i++) {
      const [one, two] = [here[i], here[i + 1]];
      if (one === undefined) break;
      const pair = two !== undefined && rocks(one) && rocks(two) ? two : null;
      const own = pair === null ? one.own : around(one.own, pair.own);
      units.push({
        side,
        parts: pair === null ? [one] : [one, pair],
        at: mid(own),
        long: pair === null ? PILL.long : Math.max(PILL.rocker, own[long]),
      });
      if (pair !== null) i++;
    }
    return units;
  });
}

/** How far off its case a button stands and its height there, in a room of `free`. */
function fitted(free: number): { off: number; thick: number } {
  const { sign, least } = PILL;
  const thick = Math.min(PILL.thick, Math.max(least, Math.min(sign, free), free - 2 * PILL.off));
  return { thick, off: Math.min(PILL.off, Math.max(0, (free - thick) / 2)) };
}

/** The stage as an item's own coordinates have it, where its case runs over the stage's edges: over those at its ends
 *  (`across`), over the upper one and the foot (`down`) or over all of them; null where it stands whole. */
type Within = { readonly stage: Box; readonly across: boolean; readonly down: boolean } | null;

/** Whether the case runs over the stage's edge on a side. */
const runsOver = (within: Within, side: CaseSide): boolean =>
  within !== null && (lies(side) ? within.down : within.across);

/** The buttons of an item's side with where the middle of each stands along it, and the case's edge there. `within`:
 *  they stay in the stage, and on an edge that the case runs over off the display and the keys that reach there (`clear`
 *  false where one has no such place). */
function standAt(item: SceneItem, units: readonly Unit[], s: Silhouette | null, side: CaseSide, within: Within = null) {
  const here = units.filter((u) => u.side === side);
  const middles = along(
    here.map((u) => u.at),
    here.map((u) => u.long),
  );
  const taken: [number, number][] = [];
  const stage = within?.stage;
  if (stage !== undefined && runsOver(within, side))
    for (const b of keptOf(item, units))
      if (reachOut(b, side) > reachOut(stage, side) - CLOSE_SIGN)
        taken.push(lies(side) ? [b.x, b.x + b.w] : [b.y, b.y + b.h]);
  const span: [number, number] | null =
    stage === undefined
      ? null
      : lies(side)
        ? [
            Math.max(stage.x, phoneBox(item).x) + OVER,
            Math.min(stage.x + stage.w, reachOut(phoneBox(item), "right")) - OVER,
          ]
        : [stage.y + OVER, stage.y + stage.h - OVER];
  return here.map((u, i) => {
    // the sign of the lid stands off the middle of a case that it lies on, where the maker's name is
    const lid = span !== null && runsOver(within, side) && u.parts.every((p) => p.name === "");
    const wished = lid ? span[0] + (span[1] - span[0]) / 4 : (middles[i] ?? u.at);
    const free = span === null ? wished : besideAll(wished, u.long, span, taken);
    const at = free ?? wished;
    taken.push([at - u.long / 2, at + u.long / 2]);
    return { u, at, edge: caseAt(item, s, side, at - u.long / 2, at + u.long / 2), clear: free !== null };
  });
}

/** What of an item has to stand in the stage where its case may run over the edges: its displays, and its keys but
 *  those that a button beside the case stands for. */
function keptOf(item: SceneItem, units: readonly Unit[]): Box[] {
  const beside = new Set(units.flatMap((u) => u.parts.map((p) => p.place)));
  return [
    ...item.screens.map((d) => d.box),
    ...item.places.flatMap((p, i) => ("key" in p && !beside.has(i) ? [shapeBox(p.shape)] : [])),
  ];
}

/** Where along an edge a sign on the case has its middle: at `at`, or as near to it as it is off all of `taken` (the
 *  places from and to that others have there) and within `from` and `to`; null where it has no room. */
function besideAll(
  at: number,
  long: number,
  [from, to]: readonly [number, number],
  taken: readonly (readonly [number, number])[],
): number | null {
  const half = long / 2;
  const may = [at, from + half, to - half, ...taken.flatMap(([a, b]) => [a - OVER - half, b + OVER + half])].filter(
    (m) =>
      m - half >= from - 0.01 &&
      m + half <= to + 0.01 &&
      taken.every(([a, b]) => m + half <= a - OVER + 0.01 || m - half >= b + OVER - 0.01),
  );
  return may.length === 0 ? null : may.reduce((a, b) => (Math.abs(b - at) < Math.abs(a - at) ? b : a));
}

/** How far the case stands back at the outermost button of a side from where it reaches farthest there. */
function backAt(item: SceneItem, units: readonly Unit[], s: Silhouette | null, side: CaseSide): number {
  const whole = reachOut(phoneBox(item), side);
  return Math.min(...standAt(item, units, s, side).map(({ edge }) => whole - edge));
}

/** An item's buttons laid beside its case, each no farther out than `most` from it: by its places. */
function laidOut(
  item: SceneItem,
  units: readonly Unit[],
  s: Silhouette | null,
  most: Readonly<Record<CaseSide, number>>,
  close: boolean,
  within: Within,
): Map<number, { shape: { rect: Box }; pill: Pill }> {
  const { touch, out } = PILL;
  const laid = new Map<number, { shape: { rect: Box }; pill: Pill }>();
  for (const side of ["left", "top", "right"] as const) {
    const here = standAt(item, units, s, side, within);
    if (here.length === 0) continue;
    const free = most[side] + (close ? backAt(item, units, s, side) : 0);
    // over the case, where that runs over the stage's edge, a button has all its height
    const { off, thick } = fitted(runsOver(within, side) ? Math.max(CLOSE_SIGN, free) : free);
    const last = reachOut(phoneBox(item), side) + most[side];
    here.forEach(({ u, at, edge }, i) => {
      const line = Math.min(last - off - thick, edge + off);
      // as much of it in the stage as of one that has all its room
      const foot = Math.min(line, last - PILL.off - PILL.thick);
      // a finger has a little beyond the button's ends, up to half the way to the next one
      const beyond = (n: number) => {
        const o = here[n];
        return o === undefined ? touch : Math.min(touch, (Math.abs(o.at - at) - (u.long + o.u.long) / 2) / 2);
      };
      const [before, after] = [beyond(i - 1), beyond(i + 1)];
      const half = u.long / u.parts.length;
      const box = boxAt(side, at, u.long, line, line + thick);
      u.parts.forEach(({ place, own }, n) => {
        const from = at - u.long / 2 + n * half;
        const [low, high] = [n === 0 ? before : 0, n === u.parts.length - 1 ? after : 0];
        laid.set(place, {
          shape: { rect: boxAt(side, from + (half + high - low) / 2, half + low + high, foot, foot + out) },
          pill: { box, side, own, part: n, of: u.parts.length, tight: line < edge + (within === null ? -0.5 : 1.1) },
        });
      });
    });
  }
  return laid;
}

/** The ways that buttons stand in: across the phone, beside its left or right edge, and down it, over its top. */
export function pillWays(scene: Pick<Scene, "items">): { across: boolean; down: boolean } {
  const all = scene.items.flatMap((i) => i.places.flatMap((p) => (p.pill ? [p.pill.side] : [])));
  return { across: all.some((s) => !lies(s)), down: all.some(lies) };
}

/** How much lower than in its middle a phone stands in the stage, for a button on its upper edge that has no room for its
 *  sign `over` it there, and never past the stage's foot. */
function lower(scene: Scene, height: number, over: number): number {
  const stands = standing(scene);
  const under = (height + scene.h) / 2 - stands.y - stands.h;
  if (over < 0 || under < 0) return 0;
  // in whole device pixels: the phone's display keeps its own
  return Math.floor(Math.max(0, Math.min(SIGN_ROOM - over, under)) * scene.dpr) / scene.dpr;
}

/** An item with how far its phone reaches, as its picture was read; as it is where that was not. */
function read(item: SceneItem, s: Silhouette | null): SceneItem {
  const reach = s === null ? null : reachIn(s);
  const [from, to] = reach
    ? [pictureToScene(item, reach[0], reach[1]), pictureToScene(item, reach[2], reach[3])]
    : [null, null];
  return from === null || to === null
    ? item
    : { ...item, reach: { x: from[0], y: from[1], w: to[0] - from[0], h: to[1] - from[1] } };
}

/** What a phone that takes all of its window has before it along a way with `free` beside it, where it has to have
 *  `before` and `after`: its middle, or as far off it as these want. */
function closeAt(free: number, before: number, after: number): number {
  return Math.max(before, Math.min(free - after, free / 2));
}

/** The scene with a button beside each key of an edge and the lid's, and the room for them at both ends of the way they
 *  stand in: the phone itself stays in its middle, but for the few pixels of `lower`. `room`: the stage's; `cases`: how
 *  far the phone reaches in a view's picture, null until it is read. `takes`: a phone that takes all of a phone's window
 *  stands where it and its buttons have the room; `cramped` where they don't. */
export function withPills(
  scene: Scene,
  face: Pick<Face, "names" | "kinds" | "places">,
  room: { readonly width: number; readonly height: number },
  cases: (view: string) => Silhouette | null,
  takes: Takes = "crisp",
): Scene {
  const close = takes !== "crisp";
  const places = keyPlaces(face);
  const units = scene.items.map((item) => unitsOf(item, face, places));
  if (!close && units.every((u) => u.length === 0)) return scene;
  const stood = close ? scene.items.map((item) => read(item, cases(item.view))) : scene.items;
  const beside = (u: readonly Unit[]) => u.some((o) => !lies(o.side));
  const all = stood.map(phoneBox).reduce(around);
  const [dx, dy] = [(room.width - scene.w) / 2, (room.height - scene.h) / 2];
  // what the stage has for them at each end: less than none where the case runs over it; one that the phone itself does
  // not fit scrolls, and has all they take
  const free = (there: number, fits: boolean, runs: boolean) =>
    runs ? Math.min(PILL_ROOM, there) : fits ? Math.min(PILL_ROOM, Math.max(0, there)) : PILL_ROOM;
  const onTop = units.some((u) => u.some((o) => lies(o.side)));
  const [wide, high] = [room.width - all.w, room.height - all.h];
  const several = units.filter(beside).length > 1;
  // what it has to have at each side, and where it stands for it off the middle, in whole device pixels: the phone's
  // display keeps its own
  const wants = (side: CaseSide) => {
    const back = stood.flatMap((item, i) => {
      const u = units[i] ?? [];
      return u.some((o) => o.side === side) ? [several ? 0 : backAt(item, u, cases(item.view), side)] : [];
    });
    return back.length === 0 ? CLOSE : Math.max(CLOSE, CLOSE_SIGN - Math.min(...back));
  };
  const has = close ? { left: wants("left"), right: wants("right"), top: wants("top") } : null;
  const pixels = (v: number) => Math.round(v * scene.dpr) / scene.dpr;
  const thin = has !== null && wide < has.left + has.right - 0.5;
  const low = has !== null && high < has.top + CLOSE - 0.5;
  // a case that runs over two edges: it begins as near to the first as its last key stands at the other one, and as far
  // from it as its first key or display stands at that one; between them where its own edge has its buttons beside it
  const kept = takes === "over" ? stood.flatMap((item, i) => keptOf(item, units[i] ?? [])).reduce(around) : null;
  const run = (from: number, to: number, stage: number, wished: number) => {
    const [least, most] = [OVER - from, stage - OVER - to];
    return least > most ? null : Math.max(least, Math.min(wished, most));
  };
  const [left, right] = (["left", "right"] as const).map((side) => units.some((u) => u.some((o) => o.side === side)));
  const over = {
    x:
      kept === null || has === null || !thin
        ? null
        : run(
            kept.x - all.x,
            kept.x + kept.w - all.x,
            room.width,
            left === right ? wide / 2 : left ? has.left : wide - has.right,
          ),
    y:
      kept === null || has === null || !low
        ? null
        : run(kept.y - all.y, kept.y + kept.h - all.y, room.height, onTop ? has.top : high / 2),
  };
  const start = over.x ?? (has !== null && wide >= 0 ? closeAt(wide, has.left, has.right) : null);
  const aside = start === null ? 0 : pixels(start - all.x - dx);
  const top = over.y ?? (has !== null && high >= 0 ? closeAt(high, has.top, CLOSE) : null);
  const down =
    top !== null ? pixels(top - all.y - dy) : has === null && onTop ? lower(scene, room.height, all.y + dy) : 0;
  const within: Within =
    over.x === null && over.y === null
      ? null
      : {
          stage: { x: -dx - aside, y: -dy - down, w: room.width, h: room.height },
          across: over.x !== null,
          down: over.y !== null,
        };
  const blocked =
    within !== null &&
    stood.some((item, i) =>
      (["left", "top", "right"] as const).some((side) =>
        standAt(item, units[i] ?? [], cases(item.view), side, within).some((o) => !o.clear),
      ),
    );
  const cramped = (thin && over.x === null) || (low && over.y === null) || blocked;
  // several phones in a row share what is free
  const share = wide / (2 * units.filter(beside).length);
  const most = {
    left: free(several ? share : all.x + dx + aside, wide >= 0, over.x !== null),
    right: free(several ? share : room.width - dx - all.x - all.w - aside, wide >= 0, over.x !== null),
    top: free(all.y + dy + down, high >= 0, over.y !== null),
  };
  // in whole device pixels: the phone's display keeps its own
  const whole = (v: number) => Math.ceil(Math.max(0, v) * scene.dpr) / scene.dpr;
  /** What a scene takes at an item's side for them, less the picture's ground there. */
  const past = (item: SceneItem, side: CaseSide) =>
    most[side] + reachOut(phoneBox(item), side) - reachOut(item.body, side);
  const grown = units.map((u, i) => {
    const item = stood[i];
    return item === undefined || !beside(u) ? 0 : whole(Math.max(past(item, "left"), past(item, "right")));
  });
  // the box holds the phone off its middle by twice as much at one end
  const [lowered, raised] = [2 * Math.max(0, down), 2 * Math.max(0, -down)];
  const under = onTop ? whole(Math.max(...stood.map((item) => past(item, "top"))) - lowered) : 0;
  const y = under + lowered;
  let x = 2 * Math.max(0, aside);
  const items = stood.map((item, i) => {
    const laid = laidOut(item, units[i] ?? [], cases(item.view), most, close, within);
    const own = grown[i] ?? 0;
    x += own;
    const at = shifted(
      {
        ...item,
        places: item.places.map((p, n) => {
          const by = laid.get(n);
          // the lid answers all along its edge, not at its button alone
          return by === undefined ? p : "key" in p ? { ...p, ...by } : { ...p, pill: by.pill };
        }),
      },
      x,
      y,
    );
    x += own;
    return at;
  });
  x += 2 * Math.max(0, -aside);
  // each way all of it stands in the stage, or what is kept where its case runs over that
  const keeps = (runs: { across: boolean; down: boolean }): Box => {
    const [entire, still] = [
      standing({ items }),
      items.flatMap((item, i) => keptOf(item, units[i] ?? [])).reduce(around),
    ];
    const [h, v] = [runs.across ? still : entire, runs.down ? still : entire];
    return { x: h.x, y: v.y, w: h.w, h: v.h };
  };
  return {
    ...scene,
    w: scene.w + x,
    h: scene.h + y + under + raised,
    items,
    ...(cramped && { cramped }),
    ...(within !== null && { kept: keeps(within) }),
  };
}
