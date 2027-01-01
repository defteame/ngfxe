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
// On a phone's window a phone that is as large as its stage lets it (`fitsBetween`, and every other that is larger so
// than at a crisp size, `features/phone/stage/fitRoom.ts`'s `largestWay`) counts them (`close`): it is as large as it
// can be with itself and every sign beside it whole. The room at a side without a button is the phone's, so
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
  type PillGround,
  type Scene,
  type SceneItem,
} from "./scene";
import { edgeOf, reachIn, toneOf, type CaseSide, type Silhouette } from "./silhouette";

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

/** What a phone that takes all of a phone's window (`close`) leaves between itself and the window's edges, CSS pixels:
 *  its case, and where that runs over them (`over`) each of its keys and signs. */
export const CLOSE = 6;

/** The same of its display where its case runs over the window's edges, whose frame is round it, CSS pixels. */
export const OVER = 3;

/** How much larger than a crisp size it has to be to stand between two (`./scene.ts`'s `betweenFit`). */
export const CLOSE_GAIN = 1.02;

/** The same as `CLOSE` at a side with a button, CSS pixels: its sign as far from the edge, clear of the case by four. */
const CLOSE_SIGN = 4 + PILL.sign + CLOSE;

/** How high a button is that stands on the case: its sign and as much round it. */
const CASE_THICK = PILL.sign + 4;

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
 *  else the `whole` case's there, which its caller has measured: a sign asks at hundreds of places. */
function caseAt(
  item: SceneItem,
  s: Silhouette | null,
  side: CaseSide,
  whole: number,
  from: number,
  to: number,
): number {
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

/** Where the lid's button has its middle along an edge, `strip` the lid's place there and `whole` the case, each from and
 *  how long: on an edge that runs down at the middle of the phone, where a hand opens it, as far as the strip reaches
 *  under all of the button; on one that lies at the middle of the strip. */
function lidAt(side: CaseSide, strip: readonly [number, number], whole: readonly [number, number]): number {
  const [middle, half] = [strip[0] + strip[1] / 2, PILL.long / 2];
  if (lies(side) || strip[1] <= PILL.long) return middle;
  return Math.min(Math.max(whole[0] + whole[1] / 2, strip[0] + half), strip[0] + strip[1] - half);
}

/** The buttons of an item, in order along each edge. */
function unitsOf(item: SceneItem, face: Pick<Face, "names">, places: readonly (KeyPlace | null)[]): Unit[] {
  const body = caseBox(item);
  const all = item.places.flatMap((p, place) => {
    const own = shapeBox(p.shape);
    if ("move" in p) {
      const side = sideOf(own, body);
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
      const lid = "move" in (item.places[one.place] ?? {});
      units.push({
        side,
        parts: pair === null ? [one] : [one, pair],
        at: lid ? lidAt(side, [own[from], own[long]], [body[from], body[long]]) : mid(own),
        long: pair === null ? PILL.long : Math.max(PILL.rocker, own[long]),
      });
      if (pair !== null) i++;
    }
    // the lid's may stand past a key that is before its strip's middle
    return units.sort((a, b) => a.at - b.at);
  });
}

/** How far off its case a button stands, its height there and how far it is off the stage's edge, in a room of `free`;
 *  `close`: its sign as far off that edge as `CLOSE`. */
function fitted(free: number, close: boolean): { off: number; thick: number; end: number } {
  const { sign, least } = PILL;
  if (close) {
    const middle = CLOSE + sign / 2;
    const thick = Math.min(PILL.thick, 2 * (Math.max(CLOSE_SIGN, free) - PILL.off - middle));
    return { off: PILL.off, thick, end: middle - thick / 2 };
  }
  const thick = Math.min(PILL.thick, Math.max(least, Math.min(sign, free), free - 2 * PILL.off));
  const off = Math.min(PILL.off, Math.max(0, (free - thick) / 2));
  return { thick, off, end: off };
}

/** The stage as an item's own coordinates have it, where its case runs over the stage's edges: over those at its ends
 *  (`across`), over the upper one and the foot (`down`) or over all of them; null where it stands whole. */
type Within = { readonly stage: Box; readonly across: boolean; readonly down: boolean } | null;

/** Whether the case runs over the stage's edge on a side. */
const runsOver = (within: Within, side: CaseSide): boolean =>
  within !== null && (lies(side) ? within.down : within.across);

/** The inks of a sign on a picture's case, as `features/phone/closeup/EdgePills.module.css` has them: how light the one for
 *  a light ground and the one for a dark one are, and the least contrast of either with all that is under it. */
const INK = { light: 0.0106, dark: 0.8, least: 3 } as const;

/** Where a sign may stand on the case: how far off its key's place along the edge and how much farther in than it has to
 *  be, CSS pixels, by steps; and what a step aside, a ground of two tones and a key under the button's ends, which show
 *  while it is pressed, count for, as such pixels: a sign goes a little way for a plain ground, and none for one that is
 *  nearly as plain. */
const RIM = { aside: 400, deep: 30, step: 2, moved: 6, inward: 2, uneven: 12, crowded: 40 } as const;

const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

/** What a sign has under it in a box on the case, and how uneven that is; null where it can't be read there, or some of
 *  it is off the case. */
function groundIn(item: SceneItem, s: Silhouette | null, b: Box): { on: PillGround; uneven: number } | null {
  if (item.picture === null) return { on: "drawn", uneven: 0 };
  if (s === null) return null;
  if (s.tone === null) return { on: "light", uneven: 0 };
  const [x0, y0, x1, y1] = item.picture.src;
  const { x, y, w, h } = item.body;
  const [kx, ky] = [(x1 - x0) / w, (y1 - y0) / h];
  const at = (px: number, py: number) => [x0 + (px - x) * kx, y0 + (py - y) * ky] as const;
  const seen = toneOf(s.tone, ...at(b.x, b.y), ...at(b.x + b.w, b.y + b.h));
  if (seen === null) return null;
  const [dark, light] = seen;
  const [onLight, onDark] = [contrast(dark, INK.light), contrast(light, INK.dark)];
  if (dark <= INK.light || Math.max(onLight, onDark) < INK.least)
    return light < INK.dark && onDark >= INK.least ? { on: "dark", uneven: 0 } : null;
  return { on: onLight >= onDark ? "light" : "dark", uneven: Math.log2(contrast(light, dark)) };
}

const meet = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

/** Where the signs of a side stand that have no room beside the case, each `wished` along it: on the case, as near to
 *  their keys and to its edge as there is a plain ground, off every key and display, all as far in; null for one that has
 *  no such place. `last`: the stage's edge there; `taken`: what others have along it, `span`: what there is of it;
 *  `whole`: how far the case reaches there. */
function onRim(
  item: SceneItem,
  s: Silhouette | null,
  side: CaseSide,
  units: readonly { readonly u: Unit; readonly wished: number }[],
  last: number,
  taken: readonly (readonly [number, number])[],
  span: readonly [number, number] | null,
  whole: number,
): ({ at: number; mid: number; on: PillGround } | null)[] {
  if (units.length === 0) return [];
  const half = CASE_THICK / 2;
  // every key, one on the rim too
  const others = [
    ...item.screens.map((d) => d.box),
    ...(item.marks ?? []),
    ...item.places.flatMap((p) => ("key" in p ? [shapeBox(p.shape)] : [])),
  ].map((b) => grownBy(b, 1));
  const [from, to] = span ?? [-Infinity, Infinity];
  const quarter = CASE_THICK / 4;
  let best: { cost: number; at: ({ at: number; mid: number; on: PillGround } | null)[] } | null = null;
  const reach = last - CLOSE - PILL.sign / 2;
  for (let deep = 0; deep <= RIM.deep; deep += RIM.step) {
    if (best !== null && RIM.inward * deep * units.length >= best.cost) break;
    const has = [...taken];
    let cost = RIM.inward * deep * units.length;
    const row = units.map(({ u, wished }) => {
      // a rocker's signs are all along it
      const long = u.parts.length > 1 ? u.long : CASE_THICK;
      let own: { cost: number; at: number; mid: number; on: PillGround } | null = null;
      for (let n = 0; n <= (2 * RIM.aside) / RIM.step; n++) {
        const aside = Math.ceil(n / 2) * RIM.step;
        const far = aside === 0 ? 0 : RIM.moved + aside;
        if (own !== null && far >= own.cost) break;
        const at = wished + (n % 2 === 0 ? aside : -aside);
        const [a, b] = [at - u.long / 2, at + u.long / 2];
        if (a < from - 0.01 || b > to + 0.01 || has.some(([c, d]) => b > c - OVER + 0.01 && a < d + OVER - 0.01))
          continue;
        // the case is round there: its least along the sign
        const edges = [-2, -1, 0, 1].map((i) => caseAt(item, s, side, whole, at + i * quarter, at + (i + 1) * quarter));
        const mid = Math.min(reach, ...edges.map((e) => e - CLOSE - PILL.sign / 2)) - deep;
        const box = boxAt(side, at, long, mid - half, mid + half);
        if (others.some((o) => meet(o, box))) continue;
        const ground = groundIn(item, s, box);
        if (ground === null) continue;
        const crowded = others.some((o) => meet(o, boxAt(side, at, u.long, mid - half, mid + half))) ? RIM.crowded : 0;
        const it = far + RIM.uneven * ground.uneven + crowded;
        if (own === null || it < own.cost) own = { cost: it, at, mid, on: ground.on };
      }
      // one without a place counts for more than all that the others may gain
      cost += own?.cost ?? 1000;
      if (own !== null) has.push([own.at - u.long / 2, own.at + u.long / 2]);
      return own;
    });
    if (best === null || cost < best.cost) best = { cost, at: row };
  }
  return best?.at ?? units.map(() => null);
}

/** The buttons of an item's side with where the middle of each stands along it, and the case's edge there. `last`: the
 *  stage's edge; `room`: the least beside the case that one takes there. One with less stands on the case (`rim`), or
 *  nowhere (`clear` false). `within`: all stay in the stage, where the case runs over its edges. */
function standAt(
  item: SceneItem,
  units: readonly Unit[],
  s: Silhouette | null,
  side: CaseSide,
  within: Within = null,
  last = Infinity,
  room = 0,
) {
  const here = units.filter((u) => u.side === side);
  const middles = along(
    here.map((u) => u.at),
    here.map((u) => u.long),
  );
  const phone = phoneBox(item);
  const whole = reachOut(phone, side);
  const stage = within?.stage;
  const runs = stage !== undefined && runsOver(within, side);
  const span: [number, number] | null =
    stage === undefined
      ? null
      : lies(side)
        ? [Math.max(stage.x, phone.x) + CLOSE, Math.min(stage.x + stage.w, reachOut(phone, "right")) - CLOSE]
        : [stage.y + CLOSE, stage.y + stage.h - CLOSE];
  const placed: [number, number][] = [];
  const edgeAt = (u: Unit, at: number) => caseAt(item, s, side, whole, at - u.long / 2, at + u.long / 2);
  const all = here.map((u, i) => {
    // the sign of the lid stands off the middle of a case that it lies on, where the maker's name is
    const lid = span !== null && runs && u.parts.every((p) => p.name === "");
    const wished = lid ? span[0] + (span[1] - span[0]) / 4 : (middles[i] ?? u.at);
    const at = (span === null ? null : besideAll(wished, u.long, span, placed)) ?? wished;
    const beside = last - edgeAt(u, at) >= room;
    if (beside) placed.push([at - u.long / 2, at + u.long / 2]);
    return { u, wished, at, beside };
  });
  const rim = onRim(
    item,
    s,
    side,
    all.filter((o) => !o.beside),
    last,
    placed,
    span,
    whole,
  );
  let n = 0;
  return all.map(({ u, at, beside }) => {
    const on = beside ? null : (rim[n++] ?? null);
    return { u, at: on?.at ?? at, edge: edgeAt(u, on?.at ?? at), rim: on, clear: beside || on !== null };
  });
}

/** What of an item has to stand in the stage where its case may run over the edges, and how far from them: its displays,
 *  and its keys but those that a button beside the case stands for. */
function keptOf(item: SceneItem, units: readonly Unit[]): { readonly box: Box; readonly gap: number }[] {
  const beside = new Set(units.flatMap((u) => u.parts.map((p) => p.place)));
  return [
    ...item.screens.map((d) => ({ box: d.box, gap: OVER })),
    ...item.places.flatMap((p, i) => ("key" in p && !beside.has(i) ? [{ box: shapeBox(p.shape), gap: CLOSE }] : [])),
  ];
}

/** A box with `by` round it. */
const grownBy = (b: Box, by: number): Box => ({ x: b.x - by, y: b.y - by, w: b.w + 2 * by, h: b.h + 2 * by });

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

/** How far a key on the case, or the case itself, reaches out at the buttons of a side past the phone's own box: a
 *  skin's box is that of the body, and a key may stand out from it. */
function bumpAt(item: SceneItem, units: readonly Unit[], s: Silhouette | null, side: CaseSide): number {
  const whole = reachOut(phoneBox(item), side);
  return Math.max(0, ...standAt(item, units, s, side).map(({ edge }) => edge - whole));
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
    // from the case's own edge, which is not the phone's box: a rounded part has more, a key that stands out less
    const free = most[side] + (close ? backAt(item, units, s, side) : -bumpAt(item, units, s, side));
    const { off, thick: beside, end } = fitted(free, close);
    const last = reachOut(phoneBox(item), side) + most[side];
    const here = standAt(item, units, s, side, within, last, close ? CLOSE_SIGN - 0.5 : beside + end - 0.5);
    here.forEach(({ u, at, edge, rim, clear }, i) => {
      const thick = rim === null ? beside : CASE_THICK;
      const line = rim === null ? Math.min(last - end - thick, edge + off) : rim.mid - thick / 2;
      const on = clear ? (rim?.on ?? "page") : "edge";
      // as much of it in the stage as of one that has all its room
      const foot = Math.min(line, last - PILL.off - PILL.thick);
      // a finger has a little beyond the button's ends, up to half the way to the next one
      const beyond = (n: number) => {
        const o = here[n];
        // on the case the keys are near: no more than the button
        if (rim !== null) return 0;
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
          pill: { box, side, own, part: n, of: u.parts.length, on },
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
 *  sign `over` it there, and never past the stage's foot, which it is off by `under`. */
function lower(scene: Pick<Scene, "dpr">, over: number, under: number): number {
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
  const bump = (side: CaseSide) =>
    close ? 0 : Math.max(0, ...stood.map((item, i) => bumpAt(item, units[i] ?? [], cases(item.view), side)));
  const free = (side: CaseSide, there: number, fits: boolean, runs: boolean) => {
    const all = PILL_ROOM + bump(side);
    return runs ? Math.min(all, there) : fits ? Math.min(all, Math.max(0, there)) : all;
  };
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
  const keptIn = (from: readonly SceneItem[], less: number): Box =>
    from
      .flatMap((item, i) => keptOf(item, units[i] ?? []))
      .map(({ box, gap }) => grownBy(box, gap - less))
      .reduce(around);
  const kept = takes === "over" ? keptIn(stood, 0) : null;
  const run = (from: number, to: number, stage: number, wished: number) => {
    const [least, most] = [-from, stage - to];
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
  const foot = Math.max(...scene.items.map((item) => phoneBox(read(item, cases(item.view)))).map((b) => b.y + b.h));
  const stands = standing(scene);
  const down =
    top !== null
      ? pixels(top - all.y - dy)
      : has === null && onTop
        ? lower(scene, all.y + dy - bump("top"), room.height - dy - Math.max(foot, stands.y + stands.h))
        : 0;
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
        standAt(
          item,
          units[i] ?? [],
          cases(item.view),
          side,
          within,
          reachOut(within.stage, side),
          CLOSE_SIGN - 0.5,
        ).some((o) => !o.clear),
      ),
    );
  const cramped = (thin && over.x === null) || (low && over.y === null) || blocked;
  // several phones in a row share what is free
  const share = wide / (2 * units.filter(beside).length);
  const most = {
    left: free("left", several ? share : all.x + dx + aside, wide >= 0, over.x !== null),
    right: free("right", several ? share : room.width - dx - all.x - all.w - aside, wide >= 0, over.x !== null),
    top: free("top", all.y + dy + down, high >= 0, over.y !== null),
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
  // each way all of it stands in the stage, or what is kept where its case runs over that: a pixel less for the roundings
  const keeps = (runs: { across: boolean; down: boolean }): Box => {
    const [entire, still] = [grownBy(standing({ items }), CLOSE - 1), keptIn(items, 1)];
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
