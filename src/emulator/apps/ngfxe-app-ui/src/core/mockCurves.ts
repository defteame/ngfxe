// SPDX-License-Identifier: MPL-2.0
// The demo's curved skin package (`?core=demo&skins=curves`): the demo package with its front's keys outlined like a
// fitted press photo's, over the demo's own picture, so curves are edited as on the built-in phones. Rings of
// `ngfxe.skin/5` made in code, mirrored about the picture's middle (x = 300):
//
// - **lsk and rsk**: rectangles of four rounded corners (`[x, y, r]`), rsk lsk's mirror;
// - **5**: four smooth curve points, its own mirror;
// - **0**: 25 corners (a hand-traced outline);
// - **the four-way cap**: a ring of eight smooth curve points round the navigation keys, its hole a circle (a square
//   rounded to half its side); up, right, down and left are each a quarter of the ring (corner, smooth point, corner),
//   cut to the hole by a straight side, back along the hole by one curve, and closed by a straight side;
// - **the lower grips' lights**: two ellipses (four smooth points each), the right the left's mirror.
//
// Every number in hundredths, as a manifest writes it. The package is built in and read-only.

import type { Skin5Key, Skin5Light, Skin5Outline, Skin5Package, Skin5Point, Skin5View } from "@ngfxe/core";

import { mirrorRing, px, ringOf } from "./mockOutlines";

/** The curved package's centre line: the demo front's middle, picture pixels. */
export const CURVES_AXIS = 300;

/** A point. */
type P = readonly [number, number];

/** A position or a handle in hundredths. */
const xy = (p: P): [number, number] => [px(p[0]), px(p[1])];

/** A rectangle `[x, y, w, h]` with its corners rounded to `r`, clockwise from its top left. */
function rounded(rect: readonly [number, number, number, number], r: number): Skin5Outline {
  const [x, y, w, h] = rect;
  const corner = (a: number, b: number): Skin5Point => [px(a), px(b), px(r)];
  return [corner(x, y), corner(x + w, y), corner(x + w, y + h), corner(x, y + h)];
}

/** A point of the circle centred `c` of radius `r` at the angle `a` (0 at its top, growing clockwise on the
 *  picture). */
const onCircle = (c: P, r: number, a: number): P => [c[0] + r * Math.sin(a), c[1] - r * Math.cos(a)];

/** The circle's way at `a`, as `a` grows. */
const wayAt = (a: number): P => [Math.cos(a), Math.sin(a)];

/** The handle of a circle's cubic spanning `turn` radians at the angle `a`, pointing the way it is drawn (length
 *  4/3·tan(turn/4)·r). */
function handleAt(r: number, a: number, turn: number): [number, number] {
  const k = (4 / 3) * Math.tan(turn / 4) * r;
  const [wx, wy] = wayAt(a);
  return xy([k * wx, k * wy]);
}

/** The whole circle as `k` smooth curve points from its top, clockwise. */
function circleRing(c: P, r: number, k: number): Skin5Outline {
  const step = (2 * Math.PI) / k;
  return Array.from({ length: k }, (_, i): Skin5Point => {
    const a = i * step;
    const out = handleAt(r, a, step);
    return { at: xy(onCircle(c, r, a)), in: [-out[0], -out[1]], out, smooth: true };
  });
}

/** A key of the four-way cap: the quarter of its ring about the angle `mid` (two of the cap's eight cubics: its two
 *  corners and a smooth point between), cut to the hole by a straight side, along the hole back (one curve), and
 *  closed by a straight side. */
function capKeyRing(c: P, outer: number, inner: number, mid: number): Skin5Outline {
  const q = Math.PI / 4;
  const [a0, a1] = [mid - q, mid + q];
  const along = handleAt(outer, mid, q);
  const back0 = handleAt(inner, a1, -2 * q);
  const back1 = handleAt(inner, a0, -2 * q);
  return [
    { at: xy(onCircle(c, outer, a0)), out: handleAt(outer, a0, q) },
    { at: xy(onCircle(c, outer, mid)), in: [-along[0], -along[1]], out: along, smooth: true },
    { at: xy(onCircle(c, outer, a1)), in: handleAt(outer, a1, -q) },
    { at: xy(onCircle(c, inner, a1)), out: back0 },
    { at: xy(onCircle(c, inner, a0)), in: [-back1[0], -back1[1]] },
  ];
}

/** A rounded diamond of four smooth curve points about `c`, `rx` across and `ry` up and down from it, each handle
 *  along its point's level or plumb line, 0.6 of the way to its neighbour. */
function diamondRing(c: P, rx: number, ry: number): Skin5Outline {
  const across = 0.6 * rx;
  const down = 0.6 * ry;
  const point = (at: P, out: P): Skin5Point => ({ at: xy(at), in: xy([-out[0], -out[1]]), out: xy(out), smooth: true });
  return [
    point([c[0], c[1] - ry], [across, 0]),
    point([c[0] + rx, c[1]], [0, down]),
    point([c[0], c[1] + ry], [-across, 0]),
    point([c[0] - rx, c[1]], [0, -down]),
  ];
}

/** A rounded box of `k` corners about `c`, `rx` across and `ry` up and down from it (a hand-traced outline). */
function tracedRing(c: P, rx: number, ry: number, k: number): Skin5Outline {
  return Array.from({ length: k }, (_, i) => {
    const a = (2 * Math.PI * i) / k;
    const s = Math.sign(Math.cos(a)) * Math.abs(Math.cos(a)) ** 0.6;
    const t = Math.sign(Math.sin(a)) * Math.abs(Math.sin(a)) ** 0.6;
    return xy([c[0] + rx * s, c[1] + ry * t]);
  });
}

/** The curved front: the demo front with its soft keys, 5, 0, four-way cap and lower grips' lights curved. */
function curvesFront(base: Skin5View): Skin5View {
  const lsk = rounded([120, 640, 110, 50], 8);
  // the four-way cap about the navigation's middle: its ring 70 out, its hole 22
  const [c, outer, inner] = [[CURVES_AXIS, 710] as const, 70, 22];
  const ways: [string, number][] = [
    ["up", 0],
    ["right", Math.PI / 2],
    ["down", Math.PI],
    ["left", (3 * Math.PI) / 2],
  ];
  const curved: Skin5Key[] = [
    { key: "lsk", outline: lsk },
    { key: "rsk", outline: mirrorRing(lsk, CURVES_AXIS) },
    { key: "5", outline: diamondRing([CURVES_AXIS, 972.5], 52, 36) },
    { key: "0", outline: tracedRing([CURVES_AXIS, 1162.5], 52, 35, 25) },
    ...ways.map(([key, mid]) => ({ key, outline: capKeyRing(c, outer, inner, mid) })),
  ];
  const replaced = new Set(curved.map((k) => k.key));
  const others = (base.keys ?? []).filter((k) => !replaced.has(k.key));
  const left = ringOf({ ellipse: [40, 800, 22, 330] });
  const lights: Skin5Light[] = [
    ...(base.lights ?? []).filter((l) => !l.light.startsWith("side.lower-")),
    { light: "side.lower-left", glow: 24, outline: left },
    { light: "side.lower-right", glow: 24, outline: mirrorRing(left, CURVES_AXIS) },
  ];
  const hole = rounded([c[0] - inner, c[1] - inner, 2 * inner, 2 * inner], inner);
  return {
    ...base,
    keys: [...curved, ...others],
    caps: [{ keys: ways.map(([k]) => k), outline: circleRing(c, outer, 8), hole }],
    lights,
  };
}

/** The curved package: the demo package with its front curved, under the id and title given. */
export function curvesPackage(demo: Skin5Package, id: string, title: string): Skin5Package {
  return {
    ...demo,
    id,
    title,
    looks: demo.looks.map((l) =>
      l.kind === "picture" ? { ...l, views: l.views.map((v) => (v.side === "front" ? curvesFront(v) : v)) } : l,
    ),
  };
}
