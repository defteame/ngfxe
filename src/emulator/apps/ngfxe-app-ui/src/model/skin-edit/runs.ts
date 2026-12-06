// SPDX-License-Identifier: MPL-2.0
// Fair curves: a stretch of an outline's curve points that is one uniform cubic B-spline (the fit's form for a fitted
// key), read off the ring as a control polygon each time (nothing in the file marks it) and edited there.
//
// - **A run**: a uniform B-spline's span from d_j to d₍j+1₎ has controls (2d_j + d₍j+1₎)/3 and (d_j + 2d₍j+1₎)/3, so a
//   cubic side gives d_j = 2·c₁ − c₂ and d₍j+1₎ = 2·c₂ − c₁. Point j is in a run where the readings from its two sides
//   agree within [`RUN_PX`]; a ring of such points is a closed run.
// - **Moving control point j** rewrites the points it reaches as (d₍j−1₎ + 4d_j + d₍j+1₎)/6 with handles to (d₍j−1₎ +
//   2d_j)/3 and (2d_j + d₍j+1₎)/3, each `smooth`. An open run's end controls do not move; its ends keep their outward
//   handles.

import { add, len, mul, sub } from "../geom";
import { hundredths, type RingPoint } from "../skin/ring";
import type { Pt, Ring } from "./document";

/** How far the two readings of a run point's control point may differ, picture pixels. */
export const RUN_PX = 0.05;

/** A run: its first and last points (`last` after `first`, round the ring), whether it is the whole ring, and its
 *  control polygon (`controls[k]` over point `first − 1 + k`, or `first + k` for a closed run). */
export interface Run {
  readonly first: number;
  readonly last: number;
  readonly closed: boolean;
  readonly controls: readonly Pt[];
}

/** A point's position and handles in pixels, each number as the file holds it (hundredths); a handle of `[0, 0]`
 *  none. */
interface Read {
  readonly at: Pt;
  readonly in: Pt | undefined;
  readonly out: Pt | undefined;
}

const px = (x: number): number => hundredths(x) / 100;
const pxy = (q: readonly [number, number]): Pt => [px(q[0]), px(q[1])];
const handle = (q: readonly [number, number] | undefined): Pt | undefined => {
  if (q === undefined) return undefined;
  const h = pxy(q);
  return h[0] === 0 && h[1] === 0 ? undefined : h;
};

/** A point read (`Read`): a corner and a rounded corner have no handles. */
function read(p: RingPoint): Read {
  if (Array.isArray(p)) return { at: pxy([p[0], p[1]]), in: undefined, out: undefined };
  const c = p as Exclude<RingPoint, readonly number[]>;
  return { at: pxy(c.at), in: handle(c.in), out: handle(c.out) };
}

/** The cubic side leaving point `j`: its two controls, or none where the side is straight. */
function span(pts: readonly Read[], j: number): readonly [Pt, Pt] | undefined {
  const n = pts.length;
  const a = pts[j];
  const b = pts[(j + 1) % n];
  if (a === undefined || b === undefined || a.out === undefined || b.in === undefined) return undefined;
  return [add(a.at, a.out), add(b.at, b.in)];
}

/** The control point at point `j` read from the side arriving at it and from the side leaving it, where both are
 *  cubics. */
function readings(pts: readonly Read[], j: number): readonly [Pt, Pt] | undefined {
  const n = pts.length;
  const before = span(pts, (j + n - 1) % n);
  const after = span(pts, j);
  if (before === undefined || after === undefined) return undefined;
  return [sub(mul(before[1], 2), before[0]), sub(mul(after[0], 2), after[1])];
}

/** Whether point `j` lies in a run. */
function inRun(pts: readonly Read[], j: number): Pt | undefined {
  const r = readings(pts, j);
  if (r === undefined || len(sub(r[0], r[1])) > RUN_PX) return undefined;
  return mul(add(r[0], r[1]), 0.5);
}

/** The runs of the ring `ring`, each from its first point round the ring. */
export function runsOf(ring: Ring): Run[] {
  const pts = ring.map(read);
  const n = pts.length;
  if (n < 3) return [];
  const d = pts.map((_, j) => inRun(pts, j));
  const all = d.filter((q): q is Pt => q !== undefined);
  if (all.length === n) return [{ first: 0, last: n - 1, closed: true, controls: all }];
  const out: Run[] = [];
  // start where a run starts: a point in one whose point before is not
  for (let first = 0; first < n; first++) {
    if (d[first] === undefined || d[(first + n - 1) % n] !== undefined) continue;
    let last = first;
    while (d[(last + 1) % n] !== undefined) last = (last + 1) % n;
    const before = span(pts, (first + n - 1) % n);
    const after = span(pts, last);
    if (before === undefined || after === undefined) continue;
    const controls: Pt[] = [sub(mul(before[0], 2), before[1])];
    for (let j = first; ; j = (j + 1) % n) {
      const q = d[j];
      if (q !== undefined) controls.push(q);
      if (j === last) break;
    }
    controls.push(sub(mul(after[1], 2), after[0]));
    out.push({ first, last, closed: false, controls });
  }
  return out;
}

/** The run whose control polygon has a control point standing over point `i` that moves (an open run's ends do not),
 *  and that control point's index in it. */
export function runAt(ring: Ring, i: number): { readonly run: Run; readonly k: number } | undefined {
  const n = ring.length;
  for (const run of runsOf(ring)) {
    if (run.closed) return { run, k: (((i - run.first) % n) + n) % n };
    const k = (((i - run.first) % n) + n) % n;
    const count = run.controls.length - 2;
    if (k < count) return { run, k: k + 1 };
  }
  return undefined;
}

/** A point written in hundredths, with handles (`[0, 0]` left out) and `smooth`. */
function written(at: Pt, hin: Pt, hout: Pt): RingPoint {
  const p = pxy(at);
  const i = pxy(hin);
  const o = pxy(hout);
  const none = (h: Pt) => h[0] === 0 && h[1] === 0;
  return {
    at: [p[0], p[1]],
    ...(none(i) ? {} : { in: [i[0], i[1]] as [number, number] }),
    ...(none(o) ? {} : { out: [o[0], o[1]] as [number, number] }),
    smooth: true,
  };
}

/** The ring with control point `k` of `run` moved to `to`: the points it reaches rewritten; null where `k` is an
 *  open run's end. */
export function movedControl(ring: Ring, run: Run, k: number, to: Pt): RingPoint[] | null {
  const n = ring.length;
  const c = run.controls;
  const m = c.length;
  if (k < 0 || k >= m || (!run.closed && (k === 0 || k === m - 1))) return null;
  const d = c.map((q, j) => (j === k ? to : q));
  const ctl = (j: number): Pt => (run.closed ? (d[((j % m) + m) % m] ?? [0, 0]) : (d[j] ?? [0, 0]));
  // control j stands over point `base + j`
  const base = run.closed ? run.first : run.first - 1;
  const out: RingPoint[] = [...ring];
  const point = (j: number) => (((base + j) % n) + n) % n;
  for (const j of [k - 1, k, k + 1]) {
    if (!run.closed && (j < 0 || j >= m)) continue;
    const i = point(j);
    const old = read(ring[i] ?? [0, 0]);
    const inTip = mul(add(ctl(j - 1), mul(ctl(j), 2)), 1 / 3);
    const outTip = mul(add(mul(ctl(j), 2), ctl(j + 1)), 1 / 3);
    if (!run.closed && j === 0) {
      // the run's first end: its position and its handle away from the run kept, its handle into the run rewritten
      out[i] = endPoint(ring[i], old, old.in, sub(outTip, old.at));
    } else if (!run.closed && j === m - 1) {
      out[i] = endPoint(ring[i], old, sub(inTip, old.at), old.out);
    } else {
      const at = mul(add(add(ctl(j - 1), mul(ctl(j), 4)), ctl(j + 1)), 1 / 6);
      out[i] = written(at, sub(inTip, at), sub(outTip, at));
    }
  }
  return out;
}

/** An open run's end point with its handles `hin` and `hout`: its position and `smooth` as they were. */
function endPoint(p: RingPoint | undefined, old: Read, hin: Pt | undefined, hout: Pt | undefined): RingPoint {
  const smooth = p !== undefined && !Array.isArray(p) && (p as { readonly smooth?: boolean }).smooth === true;
  const at = pxy(old.at);
  const i = hin === undefined ? undefined : pxy(hin);
  const o = hout === undefined ? undefined : pxy(hout);
  const some = (h: Pt | undefined): h is Pt => h !== undefined && (h[0] !== 0 || h[1] !== 0);
  if (!some(i) && !some(o)) return [at[0], at[1]];
  return {
    at: [at[0], at[1]],
    ...(some(i) ? { in: [i[0], i[1]] as [number, number] } : {}),
    ...(some(o) ? { out: [o[0], o[1]] as [number, number] } : {}),
    ...(smooth ? { smooth: true } : {}),
  };
}
