// SPDX-License-Identifier: MPL-2.0
// An `ngfxe.skin/5` outline drawn as the skin crate draws it (`ngfxe_skin::ring`, ported step for step): its pieces
// (lines and cubics), SVG path data and chord ring, for the editor to draw while a person drags. It never decides
// validity (the crate's `Ring::fault`): an invalid ring is drawn as the crate draws it. Every step uses + − × ÷ and √
// only (a length is √(x·x + y·y), never `Math.hypot`), in whole hundredths, divided into pixels last, so the contract's
// ring cases (`@ngfxe/core/ring-cases.json`) hold it to the crate within 10⁻⁹ px and its path data to the crate's text.

/** A position or a handle, `[x, y]`. */
export type Xy = [number, number];

/** A point as the manifest writes it (a `[0, 0]` handle is none; a curve point with no handle is a corner). */
export type RingPoint =
  | readonly [number, number]
  | readonly [number, number, number]
  | {
      readonly at: readonly [number, number];
      readonly in?: readonly [number, number];
      readonly out?: readonly [number, number];
      readonly smooth?: boolean;
    };

/** How far a chord may stray from its cubic, picture pixels: a sixteenth of a pixel. */
export const TOLERANCE = 1 / 16;

/** The most chords one cubic is cut into. */
export const MAX_CHORDS = 256;

/** The shortest straight piece drawn and the shortest chord kept, picture pixels. */
export const MIN_LENGTH = 1e-6;

/** `MIN_LENGTH` in hundredths, the unit the drawing is worked in. */
const MIN_LENGTH_H = 1e-4;

/** A rounded corner as drawn: its reach t, handle length h, unit directions u (arriving) and v (leaving), and its
 *  cubic from P − t·u to P + t·v. */
export interface Rounding {
  readonly t: number;
  readonly h: number;
  readonly u: Xy;
  readonly v: Xy;
  readonly cubic: [Xy, Xy, Xy, Xy];
}

/** One piece of the drawing, in picture pixels: the straight piece of the side leaving point `side`, a curved side,
 *  or the rounding of point `point`. */
export type Piece =
  | { readonly kind: "line"; readonly side: number; readonly a: Xy; readonly b: Xy }
  | { readonly kind: "cubic"; readonly side: number; readonly p: [Xy, Xy, Xy, Xy] }
  | { readonly kind: "corner"; readonly point: number; readonly p: [Xy, Xy, Xy, Xy] };

/** A number in pixels rounded to whole hundredths as the crate reads it: sign(x)·⌊|x|·100 + 0.5⌋, halves away from
 *  zero. */
export function hundredths(x: number): number {
  const n = Math.floor(Math.abs(x) * 100 + 0.5);
  return x < 0 && n !== 0 ? -n : n;
}

/** A point in hundredths: its position, its radius (0 but for a rounded corner), its handles (`[0, 0]` none). */
interface Held {
  readonly at: Xy;
  readonly r: number;
  readonly hin: Xy;
  readonly hout: Xy;
}

const NONE: Xy = [0, 0];

function xyH(p: readonly [number, number] | undefined): Xy {
  return p ? [hundredths(p[0]), hundredths(p[1])] : NONE;
}

/** A curve point, `{at, in?, out?, smooth?}`. */
type CurvePoint = Exclude<RingPoint, readonly number[]>;

/** Whether a point is written as a curve point (an object; `"at" in p` would not do: an array has `at` too). */
function isCurve(p: RingPoint): p is CurvePoint {
  return !Array.isArray(p);
}

/** A point read as the crate reads it, each number rounded to hundredths. */
function held(p: RingPoint): Held {
  if (isCurve(p)) return { at: xyH(p.at), r: 0, hin: xyH(p.in), hout: xyH(p.out) };
  const r = p.length === 3 ? hundredths(p[2]) : 0;
  return { at: [hundredths(p[0]), hundredths(p[1])], r: r > 0 ? r : 0, hin: NONE, hout: NONE };
}

const isNone = (h: Xy) => h[0] === 0 && h[1] === 0;

/** A point in the crate's canonical form: hundredths, empty handles and radii left out, `smooth` only when true. */
export function canonical(p: RingPoint): RingPoint {
  const h = held(p);
  const px = (q: Xy): [number, number] => [q[0] / 100, q[1] / 100];
  const at = px(h.at);
  if (h.r > 0) return [at[0], at[1], h.r / 100];
  if (isNone(h.hin) && isNone(h.hout)) return at;
  return {
    at,
    ...(isNone(h.hin) ? {} : { in: px(h.hin) }),
    ...(isNone(h.hout) ? {} : { out: px(h.hout) }),
    ...(isCurve(p) && p.smooth === true ? { smooth: true } : {}),
  };
}

const sub = (a: Xy, b: Xy): Xy => [a[0] - b[0], a[1] - b[1]];
const div = (a: Xy, k: number): Xy => [a[0] / k, a[1] / k];
/** A vector's length, √(x·x + y·y) as the crate finds it (no `Math.hypot`). */
const len = (a: Xy): number => Math.sqrt(a[0] * a[0] + a[1] * a[1]);
function unit(a: Xy): Xy {
  const l = len(a);
  return [a[0] / l, a[1] / l];
}

/** Whether the corner at `p` between `a` before it and `b` after it turns, in whole hundredths, exactly. */
function turns(a: Xy, p: Xy, b: Xy): boolean {
  const d1 = [p[0] - a[0], p[1] - a[1]] as const;
  const d2 = [b[0] - p[0], b[1] - p[1]] as const;
  return d1[0] * d2[1] - d1[1] * d2[0] !== 0;
}

/** The points of a ring, read. */
function heldAll(points: readonly RingPoint[]): Held[] {
  return points.map(held);
}

const nextOf = (n: number, i: number) => (i + 1 >= n ? 0 : i + 1);
const prevOf = (n: number, i: number) => (i === 0 ? Math.max(n - 1, 0) : i - 1);

/** Point `i`'s rounding in hundredths (the crate's `rounding_h`). */
function roundingH(hs: readonly Held[], i: number): Rounding | undefined {
  const p = hs[i];
  if (!p || p.r <= 0) return undefined;
  const before = hs[prevOf(hs.length, i)];
  const after = hs[nextOf(hs.length, i)];
  if (!before || !after || !isNone(before.hout) || !isNone(after.hin) || !turns(before.at, p.at, after.at)) {
    return undefined;
  }
  const P = p.at;
  const u = unit(sub(P, before.at));
  const v = unit(sub(after.at, P));
  const c = u[0] * v[0] + u[1] * v[1];
  const s = Math.abs(u[0] * v[1] - u[1] * v[0]);
  const r = p.r;
  const t = (r * s) / (1 + c);
  const h = ((4 / 3) * r * Math.sqrt((1 - c) / 2)) / (1 + Math.sqrt((1 + c) / 2));
  if (!Number.isFinite(t) || !Number.isFinite(h)) return undefined;
  const k = t - h;
  return {
    t,
    h,
    u,
    v,
    cubic: [
      [P[0] - t * u[0], P[1] - t * u[1]],
      [P[0] - k * u[0], P[1] - k * u[1]],
      [P[0] + k * v[0], P[1] + k * v[1]],
      [P[0] + t * v[0], P[1] + t * v[1]],
    ],
  };
}

/** Point `i`'s rounding as drawn, in picture pixels (the crate's `Ring::rounding`): none unless it is a rounded corner
 *  whose sides are both straight and turn. */
export function rounding(points: readonly RingPoint[], i: number): Rounding | undefined {
  const r = roundingH(heldAll(points), i);
  if (!r) return undefined;
  const [a, b, c, d] = r.cubic;
  return { t: r.t / 100, h: r.h / 100, u: r.u, v: r.v, cubic: [div(a, 100), div(b, 100), div(c, 100), div(d, 100)] };
}

/** The drawing in hundredths (the crate's `pieces_h`). */
function piecesH(hs: readonly Held[]): Piece[] {
  const n = hs.length;
  const rounds = hs.map((_, i) => roundingH(hs, i));
  const out: Piece[] = [];
  hs.forEach((a, i) => {
    const ra = rounds[i];
    if (ra) out.push({ kind: "corner", point: i, p: ra.cubic });
    const j = nextOf(n, i);
    const b = hs[j];
    if (!b) return;
    if (!isNone(a.hout) || !isNone(b.hin)) {
      out.push({
        kind: "cubic",
        side: i,
        p: [a.at, [a.at[0] + a.hout[0], a.at[1] + a.hout[1]], [b.at[0] + b.hin[0], b.at[1] + b.hin[1]], b.at],
      });
    } else {
      const from = ra ? ra.cubic[3] : a.at;
      const rb = rounds[j];
      const to = rb ? rb.cubic[0] : b.at;
      if (len(sub(to, from)) >= MIN_LENGTH_H) out.push({ kind: "line", side: i, a: from, b: to });
    }
  });
  return out;
}

function scaled(p: Piece): Piece {
  const q = (c: [Xy, Xy, Xy, Xy]): [Xy, Xy, Xy, Xy] => [div(c[0], 100), div(c[1], 100), div(c[2], 100), div(c[3], 100)];
  switch (p.kind) {
    case "line":
      return { kind: "line", side: p.side, a: div(p.a, 100), b: div(p.b, 100) };
    case "cubic":
      return { kind: "cubic", side: p.side, p: q(p.p) };
    case "corner":
      return { kind: "corner", point: p.point, p: q(p.p) };
  }
}

/** The drawing (the crate's `Ring::pieces`): its pieces from point 0 round the ring, a rounded point's corner first,
 *  then the side leaving it, in picture pixels. */
export function pieces(points: readonly RingPoint[]): Piece[] {
  return piecesH(heldAll(points)).map(scaled);
}

const startOf = (p: Piece): Xy => (p.kind === "line" ? p.a : p.p[0]);

/** A cubic Bézier's point at `t` (0 to 1), its Bernstein form as the crate writes it. */
export function cubicAt(p: readonly [Xy, Xy, Xy, Xy], t: number): Xy {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return [a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0], a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1]];
}

/** |a − 2b + c|. */
const bend = (a: Xy, b: Xy, c: Xy): number => len([a[0] - 2 * b[0] + c[0], a[1] - 2 * b[1] + c[1]]);

/** How many chords a cubic in hundredths is cut into (the crate's `chord_count`). */
function chordCount(p: readonly [Xy, Xy, Xy, Xy]): number {
  const m = Math.max(bend(p[0], p[1], p[2]), bend(p[1], p[2], p[3])) / 100;
  const n = Math.ceil(Math.sqrt((6 * m) / (8 * TOLERANCE)));
  if (Number.isNaN(n) || n < 1) return 1;
  return Math.min(n, MAX_CHORDS);
}

/** The chord ring (`Ring::chords`): each cubic cut into chords, chords shorter than `MIN_LENGTH` dropped, the last
 *  joined to the first. */
export function chords(points: readonly RingPoint[]): Xy[] {
  const hs = heldAll(points);
  const ps = piecesH(hs);
  const first = ps[0];
  if (!first) return hs[0] ? [div(hs[0].at, 100)] : [];
  const out: Xy[] = [];
  const push = (q: Xy) => {
    const last = out.at(-1);
    if (!last || len(sub(q, last)) >= MIN_LENGTH_H) out.push(q);
  };
  push(startOf(first));
  for (const piece of ps) {
    if (piece.kind === "line") {
      push(piece.b);
    } else {
      const n = chordCount(piece.p);
      for (let i = 1; i <= n; i++) push(cubicAt(piece.p, i / n));
    }
  }
  for (;;) {
    const f = out[0];
    const l = out.at(-1);
    if (out.length > 1 && f && l && len(sub(l, f)) < MIN_LENGTH_H) out.pop();
    else break;
  }
  return out.map((q) => div(q, 100));
}

/** Whether a point lies inside a chord ring (the crate's `chords_contain`): the even-odd rule, the last point joined to
 *  the first. */
export function chordsContain(ring: readonly Xy[], x: number, y: number): boolean {
  const n = ring.length;
  let inside = false;
  for (let i = 0; i < n; i++) {
    const a = ring[i];
    const b = ring[(i + n - 1) % n];
    if (!a || !b) continue;
    if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) inside = !inside;
  }
  return inside;
}

/** A number of pixels in thousandths, rounded halves away from zero, in its shortest form (`436`, `436.5`,
 *  `-0.125`); one that is not finite is written 0 (the crate's `milli`). */
export function milli(x: number): string {
  const q = Number.isFinite(x) ? Math.floor(Math.abs(x) * 1000 + 0.5) : 0;
  const frac = q % 1000;
  const whole = (q - frac) / 1000;
  const sign = x < 0 && q !== 0 ? "-" : "";
  return frac === 0 ? `${sign}${whole}` : `${sign}${whole}.${String(frac).padStart(3, "0").replace(/0+$/, "")}`;
}

const xyText = (p: Xy) => `${milli(p[0])} ${milli(p[1])}`;

/** The drawing as SVG path data, `M L C Z` (`Ring::d`), in thousandths, the last straight piece left to `Z`. */
export function ringD(points: readonly RingPoint[]): string {
  const ps = pieces(points);
  const first = ps[0];
  const p0 = points[0];
  let start: Xy;
  if (first) start = startOf(first);
  else if (p0) start = div(held(p0).at, 100);
  else return "";
  let out = `M ${xyText(start)}`;
  ps.forEach((piece, k) => {
    if (piece.kind === "line") {
      if (k !== ps.length - 1) out += ` L ${xyText(piece.b)}`;
    } else {
      out += ` C ${xyText(piece.p[1])} ${xyText(piece.p[2])} ${xyText(piece.p[3])}`;
    }
  });
  return `${out} Z`;
}
