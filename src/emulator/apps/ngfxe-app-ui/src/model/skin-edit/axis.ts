// SPDX-License-Identifier: MPL-2.0
// The keypad's mirror frame in the page: `ngfxe_skin::fit::symmetry` ported line for line, so the editor mirrors in the
// frame the fit ties pairs in without asking the core. The contract's frames (`@ngfxe/core/skin-cases.json`'s
// `frames5`) hold it to the crate on every built-in picture view.
//
// **The axis** (`Axis`): a line the picture is mirrored about, and the keystone and skew of the plane it lies in (a
// keypad photographed slightly from one side). In the axis's frame (`axisFrame`: `x` across, `y` along) the plane's
// upright frame is `(x, y − skew·x / 2) / (1 + keystone·x)` (`axisRectified`), where the mirror is `x → −x`
// (`axisMirror`). `at` is the axis's point across from the keys' middle; the keystone's centre's offset along the axis
// is the skew (the oblique reflection's), so the frame stays well conditioned as the keystone goes to 0.
//
// **The frame** (`frameOf`): the axis and keystone that make each pair's middles mirror each other and put the middle
// column's middles on the axis: a damped, robust least-squares fit (`minimise`); with fewer than two pairs or a
// keystone past `KEYSTONE_MAX`, the line alone. Its words are the crate's (`frameWords`). **The parts** (`partsOfView`)
// are taken as `cargo xtask skins fit` takes them; a part's middle (`middleOfPart`) is its chord ring's area centroid,
// so where an outline starts does not move it.

import type { Skin5View } from "@ngfxe/core";

import { add, cross, dot, len, mul, sub, type Pt } from "../geom";
import { chords } from "../skin/ring";
import { CENTRE, PAIRS, partner } from "./pairs";

export type { Pt };

/** `a` made a unit's length (`[1, 0]` for none). */
function unit(a: Pt): Pt {
  const n = len(a);
  return n > 1e-12 ? [a[0] / n, a[1] / n] : [1, 0];
}

// ---- the axis (the crate's `fit::curve::Axis`) ----

/** A line the picture is mirrored about: a point on it (across from the keys' middle, where the frame found it), its
 *  unit direction, the plane's keystone across it, per pixel (0: a plain reflection), and the oblique reflection's
 *  skew: how far along the axis a point's image moves per pixel across (0: square on). */
export interface Axis {
  readonly at: Pt;
  readonly dir: Pt;
  readonly keystone: number;
  readonly skew: number;
}

/** The line `x = a + b y`, no keystone (a phone's axis as the picture shows it: near upright). */
export function axisUpright(a: number, b: number): Axis {
  return { at: [a, 0], dir: unit([b, 1]), keystone: 0, skew: 0 };
}

/** The direction across the axis, toward the picture's right of an upright axis. */
export function axisAcross(axis: Axis): Pt {
  return [axis.dir[1], -axis.dir[0]];
}

/** A point in the axis's frame: across it (signed, as `axisSide`) and along it from `at`. */
export function axisFrame(axis: Axis, p: Pt): Pt {
  const v = sub(p, axis.at);
  return [dot(v, axisAcross(axis)), dot(v, axis.dir)];
}

/** A point of the axis's frame on the picture. */
export function axisUnframe(axis: Axis, f: Pt): Pt {
  return add(axis.at, add(mul(axisAcross(axis), f[0]), mul(axis.dir, f[1])));
}

/** A point in the plane's upright frame: the axis's frame with the keystone and the skew taken out (the mirror there
 *  `x → −x`). */
export function axisRectified(axis: Axis, p: Pt): Pt {
  const f = axisFrame(axis, p);
  const w = 1 + axis.keystone * f[0];
  return [f[0] / w, (f[1] - 0.5 * axis.skew * f[0]) / w];
}

/** A point reflected about the axis, in its plane where it has a keystone or a skew. */
export function axisMirror(axis: Axis, p: Pt): Pt {
  if (axis.keystone === 0 && axis.skew === 0) {
    const v = sub(p, axis.at);
    const along = mul(axis.dir, dot(v, axis.dir));
    return add(axis.at, sub(mul(along, 2), v));
  }
  const f = axisFrame(axis, p);
  const w = 1 + 2 * axis.keystone * f[0];
  return axisUnframe(axis, [-f[0] / w, (f[1] - axis.skew * f[0]) / w]);
}

/** How far a point is from the axis's line, signed (positive on the picture's right of an upright axis). */
export function axisSide(axis: Axis, p: Pt): number {
  return -cross(axis.dir, sub(p, axis.at));
}

// ---- damped least squares (the crate's `fit::solve`) ----

/** Solves `a x = b` for a symmetric positive definite `a` (`n × n`, row-major) by Cholesky; none when it is not. */
function choleskySolve(a: readonly number[], b: readonly number[], n: number): number[] | undefined {
  const l = new Array<number>(n * n).fill(0);
  const at = (v: readonly number[], i: number) => v[i] ?? 0;
  for (let i = 0; i < n; i++) {
    for (let j = 0; j <= i; j++) {
      let s = at(a, i * n + j);
      for (let k = 0; k < j; k++) s -= at(l, i * n + k) * at(l, j * n + k);
      if (i === j) {
        if (s <= 0 || !Number.isFinite(s)) return undefined;
        l[i * n + i] = Math.sqrt(s);
      } else {
        l[i * n + j] = s / at(l, j * n + j);
      }
    }
  }
  const y = new Array<number>(n).fill(0);
  for (let i = 0; i < n; i++) {
    let s = at(b, i);
    for (let k = 0; k < i; k++) s -= at(l, i * n + k) * at(y, k);
    y[i] = s / at(l, i * n + i);
  }
  const x = new Array<number>(n).fill(0);
  for (let i = n - 1; i >= 0; i--) {
    let s = at(y, i);
    for (let k = i + 1; k < n; k++) s -= at(l, k * n + i) * at(x, k);
    x[i] = s / at(l, i * n + i);
  }
  return x;
}

/** The sum of the squares. */
function cost(r: readonly number[]): number {
  let s = 0;
  for (const v of r) s += v * v;
  return s;
}

/** The sum of `f(k)` over `k` below `m`. */
function sum(m: number, f: (k: number) => number): number {
  let s = 0;
  for (let k = 0; k < m; k++) s += f(k);
  return s;
}

/** Minimises the sum of the squared residuals (Levenberg–Marquardt, the Jacobian by forward differences) from `x`, at
 *  most `iterations` accepted steps; the parameters found. */
export function minimise(
  residuals: (x: readonly number[]) => number[],
  start: readonly number[],
  iterations: number,
): number[] {
  const n = start.length;
  let x = [...start];
  let r = residuals(x);
  let c = cost(r);
  let lambda = 1e-3;
  let accepted = 0;
  let tries = 0;
  const h = 1e-4;
  while (accepted < iterations && tries < iterations * 4) {
    tries += 1;
    const m = r.length;
    // the Jacobian, column by column
    const cols = Array.from({ length: n }, (_, j) => {
      const y = [...x];
      y[j] = (y[j] ?? 0) + h;
      const ry = residuals(y);
      return ry.map((a, k) => (a - (r[k] ?? 0)) / h);
    });
    const jtj = new Array<number>(n * n).fill(0);
    const jtr = new Array<number>(n).fill(0);
    for (let i = 0; i < n; i++) {
      const ci = cols[i] ?? [];
      jtr[i] = sum(m, (k) => (ci[k] ?? 0) * (r[k] ?? 0));
      for (let j = 0; j <= i; j++) {
        const cj = cols[j] ?? [];
        const v = sum(m, (k) => (ci[k] ?? 0) * (cj[k] ?? 0));
        jtj[i * n + j] = v;
        jtj[j * n + i] = v;
      }
    }
    for (;;) {
      const a = [...jtj];
      for (let i = 0; i < n; i++) a[i * n + i] = (a[i * n + i] ?? 0) + lambda * ((jtj[i * n + i] ?? 0) + 1e-6);
      const d = choleskySolve(
        a,
        jtr.map((v) => -v),
        n,
      );
      if (d === undefined) {
        lambda *= 10;
        if (lambda > 1e8) return x;
        continue;
      }
      const y = x.map((v, i) => v + (d[i] ?? 0));
      const ry = residuals(y);
      const cy = cost(ry);
      if (cy < c) {
        const small = d.every((v) => Math.abs(v) < 1e-3);
        x = y;
        r = ry;
        c = cy;
        lambda = Math.max(lambda / 3, 1e-7);
        accepted += 1;
        if (small) return x;
        break;
      }
      lambda *= 4;
      if (lambda > 1e8) return x;
    }
  }
  return x;
}

// ---- the frame (the crate's `fit::symmetry`) ----

/** The largest keystone a plane is taken with, per pixel: a photo's keypad is seen near square on, and a fit beyond
 *  this is the outlines' own asymmetry, not the plane's. */
export const KEYSTONE_MAX = 2.5e-4;

/** A middle key's weight in the frame's fit where three pairs or more settle it. */
const CENTRE_WEIGHT = 0.2;

/** Past this misfit an entry of the frame's fit counts less, pixels. */
const ROBUST = 1;

/** A view's mirror frame: the axis (with its plane's keystone where found), how many pairs and middle keys it came
 *  from, whether it is a plane, and its misfit. */
export interface Frame {
  readonly axis: Axis;
  readonly plane: boolean;
  readonly pairs: number;
  readonly centres: number;
  readonly misfit: number;
}

/** The line `x = a + b y` that best passes through points (least squares in x); upright through their mean x with
 *  fewer than two distinct rows. */
export function uprightThrough(points: readonly Pt[]): Axis {
  const n = Math.max(points.length, 1);
  const my = sum(points.length, (k) => points[k]?.[1] ?? 0) / n;
  const mx = sum(points.length, (k) => points[k]?.[0] ?? 0) / n;
  const syy = sum(points.length, (k) => ((points[k]?.[1] ?? 0) - my) * ((points[k]?.[1] ?? 0) - my));
  const sxy = sum(points.length, (k) => ((points[k]?.[0] ?? 0) - mx) * ((points[k]?.[1] ?? 0) - my));
  const b = syy > 1 ? sxy / syy : 0;
  return axisUpright(mx - b * my, b);
}

/** The fit of an axis of parameters `[a, b, k, d]` (the line `x = a + b y`, its keystone `k` a thousand pixels centred
 *  `d` hundred pixels along it from the height `y0`): each pair's middles mirrored onto each other, each middle key's
 *  on the axis — in the plane's upright frame. */
interface Fit {
  readonly pairs: readonly (readonly [Pt, Pt])[];
  readonly centres: readonly Pt[];
  readonly y0: number;
  readonly keystone: boolean;
  /** Each pair's weight, then each middle key's (robust: a middle far off the others' frame counts less). */
  weights: number[];
}

function fitAxis(fit: Fit, x: readonly number[]): Axis {
  const a = x[0] ?? 0;
  const b = x[1] ?? 0;
  const upright = axisUpright(a, b);
  // anchored across from the middles' mean height; the keystone's centre, as far along the axis from there as the
  // plane puts it, is carried as the skew its offset makes
  const at: Pt = [a + b * fit.y0, fit.y0];
  if (!fit.keystone) return { at, dir: upright.dir, keystone: 0, skew: 0 };
  const keystone = (x[2] ?? 0) / 1000;
  const back = (x[3] ?? 0) * 100 * Math.sqrt(1 + b * b);
  return { at, dir: upright.dir, keystone, skew: -2 * keystone * back };
}

/** Each pair's misfit (its middles' mirror apart, across and along) and each middle key's (off the axis),
 *  unweighted. */
function misfits(fit: Fit, x: readonly number[]): number[][] {
  const axis = fitAxis(fit, x);
  const r: number[][] = [];
  for (const [l, rt] of fit.pairs) {
    const a = axisRectified(axis, l);
    const b = axisRectified(axis, rt);
    r.push([a[0] + b[0], a[1] - b[1]]);
  }
  for (const c of fit.centres) r.push([axisRectified(axis, c)[0]]);
  return r;
}

function residuals(fit: Fit, x: readonly number[]): number[] {
  return misfits(fit, x).flatMap((m, i) => m.map((v) => v * (fit.weights[i] ?? 1)));
}

/** Fitted from `x`, then fitted again three times with each entry weighted by how far it is off (Huber's: past
 *  `ROBUST` pixels, the less the further); the parameters found. */
function robust(fit: Fit, start: readonly number[]): number[] {
  const centre = fit.pairs.length >= 3 ? CENTRE_WEIGHT : 1;
  const base = Array.from({ length: fit.pairs.length + fit.centres.length }, (_, i) =>
    i < fit.pairs.length ? 1 : centre,
  );
  fit.weights = [...base];
  let x = minimise((y) => residuals(fit, y), start, 100);
  for (let round = 0; round < 3; round++) {
    fit.weights = misfits(fit, x).map((m, i) => {
      const r = Math.sqrt(cost(m));
      return (base[i] ?? 1) * (r <= ROBUST ? 1 : Math.sqrt(ROBUST / r));
    });
    x = minimise((y) => residuals(fit, y), x, 100);
  }
  return x;
}

/** The misfit as it is, every entry counted alike: the root mean square. */
function misfitOf(fit: Fit, x: readonly number[]): number {
  const r = misfits(fit, x).flat();
  return Math.sqrt(cost(r) / Math.max(r.length, 1));
}

/** The frame of a view's keys: `pairs` the middles of each pair's left and right outline, `centres`
 *  those of the middle column's; none with no pair and fewer than two middles. */
export function frameOf(pairs: readonly (readonly [Pt, Pt])[], centres: readonly Pt[]): Frame | undefined {
  const mids: Pt[] = [...pairs.map(([l, r]): Pt => [(l[0] + r[0]) / 2, (l[1] + r[1]) / 2]), ...centres];
  if (mids.length < 2 || pairs.length === 0) return undefined;
  const start = uprightThrough(mids);
  const b0 = start.dir[0] / start.dir[1];
  const y0 = sum(mids.length, (k) => mids[k]?.[1] ?? 0) / mids.length;
  const line: Fit = { pairs, centres, y0, keystone: false, weights: [] };
  const x = robust(line, [start.at[0], b0]);
  const lined: Frame = {
    axis: fitAxis(line, x),
    plane: false,
    pairs: pairs.length,
    centres: centres.length,
    misfit: misfitOf(line, x),
  };
  if (pairs.length < 2) return lined;
  const plane: Fit = { pairs, centres, y0, keystone: true, weights: [] };
  const xp = robust(plane, [x[0] ?? 0, x[1] ?? 0, 0, 0]);
  const axis = fitAxis(plane, xp);
  if (Math.abs(axis.keystone) > KEYSTONE_MAX) return lined;
  return { ...lined, axis, plane: true, misfit: misfitOf(plane, xp) };
}

/** A number to `digits` decimals as the crate's words write it (Rust's `{:.N}`): its exact value rounded, a tie to the
 *  even digit; signed always where `signed`. */
function decimals(v: number, digits: number, signed = false): string {
  const negative = v < 0 || Object.is(v, -0);
  const sign = negative ? "-" : signed ? "+" : "";
  if (!Number.isFinite(v)) return `${sign}${Number.isNaN(v) ? "NaN" : "inf"}`;
  // |v| exactly: its mantissa times 2 to its exponent
  const bits = new DataView(new ArrayBuffer(8));
  bits.setFloat64(0, Math.abs(v));
  const word = bits.getBigUint64(0);
  const exponent = Number((word >> 52n) & 0x7ffn);
  const fraction = word & 0xf_ffff_ffff_ffffn;
  const mantissa = exponent === 0 ? fraction : fraction | (1n << 52n);
  const shift = (exponent === 0 ? 1 : exponent) - 1075;
  const scaled = mantissa * 10n ** BigInt(digits);
  let q: bigint;
  if (shift >= 0) {
    q = scaled << BigInt(shift);
  } else {
    const s = BigInt(-shift);
    q = scaled >> s;
    const rest = scaled - (q << s);
    const half = 1n << (s - 1n);
    if (rest > half || (rest === half && q % 2n === 1n)) q += 1n;
  }
  const text = q.toString().padStart(digits + 1, "0");
  const whole = text.slice(0, text.length - digits);
  return digits === 0 ? `${sign}${whole}` : `${sign}${whole}.${text.slice(text.length - digits)}`;
}

/** The frame in words, for a view's row (the crate's `Frame::words`). */
export function frameWords(f: Frame): string {
  const tilt = decimals(Math.atan(f.axis.dir[0] / f.axis.dir[1]) * (180 / Math.PI), 2, true);
  if (f.plane) {
    return (
      `the keypad's plane from ${f.pairs} pair(s) and ${f.centres} middle key(s): axis tilted ${tilt}°, keystone ` +
      `${decimals(f.axis.keystone * 1000, 3, true)} a thousand pixels, misfit ${decimals(f.misfit, 2)} px`
    );
  }
  const why = f.pairs < 2 ? "fewer than two pairs" : "its keystone beyond the most a photo shows";
  return (
    `the line axis alone (no plane: ${why}), from ${f.pairs} pair(s) and ${f.centres} middle key(s): tilted ` +
    `${tilt}°, misfit ${decimals(f.misfit, 2)} px`
  );
}

// ---- its parts and their middles (the crate's `symmetry::parts`, `symmetry::middle`) ----

/** The keys at a phone's edges: a front or back view shows them only as a rim or a bump, and their outline is a
 *  target placed over it, never traced (the crate's `fit::SIDE`). */
export const SIDE: readonly string[] = ["volup", "voldown", "ptt", "power", "camera"];

/** A list of names in order, to compare as a set. */
const sorted = (names: readonly string[]) => [...names].sort();

const same = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** The area centroid of a ring of points, the last joined to the first, either way round (the crate's
 *  `fit::area_centroid`): the shoelace sums taken about its first point; a ring that encloses nothing gives its
 *  points' mean. */
export function areaCentroid(ring: readonly Pt[]): Pt {
  const o = ring[0];
  if (o === undefined) return [0, 0];
  const n = ring.length;
  let a = 0;
  let cx = 0;
  let cy = 0;
  for (let i = 0; i < n; i++) {
    const p = sub(ring[i] ?? o, o);
    const q = sub(ring[(i + 1) % n] ?? o, o);
    const c = p[0] * q[1] - q[0] * p[1];
    a += c;
    cx += (p[0] + q[0]) * c;
    cy += (p[1] + q[1]) * c;
  }
  if (Math.abs(a) < 1e-12) {
    let s: Pt = [0, 0];
    for (const p of ring) s = add(s, p);
    return mul(s, 1 / n);
  }
  return [o[0] + cx / (3 * a), o[1] + cy / (3 * a)];
}

// ---- the frame of a view of ngfxe.skin/5 ----

/** The outlines a /5 view's frame is found from (`partsOfView`): a key by its index in the view's `keys`, a cap by its
 *  index in its `caps`. */
export type ViewPart = { readonly key: number } | { readonly cap: number };

/** The parts of a /5 view's frame (`partsOfView`). */
export interface ViewParts {
  readonly pairs: readonly (readonly [ViewPart, ViewPart])[];
  readonly centres: readonly ViewPart[];
}

/** A /5 key alone by its name (the crate's `symmetry::alone`): the first of the view's keys of that name that is
 *  neither placed (a side key, or pinned: the crate's `fit::placed`) nor a cap's key. */
function aloneIn(view: Skin5View, name: string): number | undefined {
  if ((view.caps ?? []).some((c) => c.keys.includes(name))) return undefined;
  const i = (view.keys ?? []).findIndex((k) => k.key === name && !(k.pinned === true || SIDE.includes(name)));
  return i < 0 ? undefined : i;
}

/** The outlines a /5 view's frame is found from, a key a person set by hand (`pinned`) left out as the fitter leaves
 *  it: each pair's keys and each key of the middle column alone (the first key of its
 *  name, neither pinned nor a cap's key); then cap by cap, each cap that carries two keys or more the view outlines,
 *  pinned or not: a pair's where its partner comes after it, else the middle column's where it is its own mirror
 *  image. A cap is set by hand where its keys' outlines are cut from it, and it is what the keypad's plane is seen by
 *  there, so it counts. */
export function partsOfView(view: Skin5View | undefined): ViewParts {
  if (view === undefined) return { pairs: [], centres: [] };
  const caps = view.caps ?? [];
  const outlined = (n: string) => (view.keys ?? []).some((k) => k.key === n);
  const takes = (ci: number) => {
    const c = caps[ci];
    return c !== undefined && c.keys.filter(outlined).length >= 2;
  };
  const pairs: (readonly [ViewPart, ViewPart])[] = [];
  for (const [a, b] of PAIRS) {
    const [i, j] = [aloneIn(view, a), aloneIn(view, b)];
    if (i !== undefined && j !== undefined) pairs.push([{ key: i }, { key: j }]);
  }
  const centres: ViewPart[] = [];
  for (const n of CENTRE) {
    const i = aloneIn(view, n);
    if (i !== undefined) centres.push({ key: i });
  }
  caps.forEach((cap, ci) => {
    if (!takes(ci)) return;
    const mine = sorted(cap.keys.map((k) => partner(k) ?? k));
    const cj = caps.findIndex((c, j) => j !== ci && takes(j) && same(sorted(c.keys), mine));
    const own = cap.keys.every((k) => {
      const p = partner(k);
      return p !== undefined && cap.keys.includes(p);
    });
    if (cj > ci) pairs.push([{ cap: ci }, { cap: cj }]);
    else if (own) centres.push({ cap: ci });
  });
  return { pairs, centres };
}

/** A /5 part's middle: the area centroid of its outline's chord ring (`../skin/ring.ts`'s `chords`), which does not
 *  depend on where the ring starts or how its points are laid out; none where it has no outline. */
export function middleOfPart(view: Skin5View | undefined, part: ViewPart): Pt | undefined {
  const outline = "key" in part ? view?.keys?.[part.key]?.outline : view?.caps?.[part.cap]?.outline;
  if (outline === undefined) return undefined;
  const ring = chords(outline);
  return ring.length === 0 ? undefined : areaCentroid(ring);
}

/** A /5 view's mirror frame: `frameOf` of its parts' middles, the area centroids of their chord rings, pinned keys
 *  left out and pinned caps counted. */
export function viewFrameOf(view: Skin5View | undefined): Frame | undefined {
  const parts = partsOfView(view);
  const pairs: (readonly [Pt, Pt])[] = [];
  for (const [a, b] of parts.pairs) {
    const [ma, mb] = [middleOfPart(view, a), middleOfPart(view, b)];
    if (ma !== undefined && mb !== undefined) pairs.push([ma, mb]);
  }
  const centres: Pt[] = [];
  for (const c of parts.centres) {
    const m = middleOfPart(view, c);
    if (m !== undefined) centres.push(m);
  }
  return frameOf(pairs, centres);
}
