// SPDX-License-Identifier: MPL-2.0
// The points tool's and Reshape's gestures under mirror mode (`./mirrored.ts`'s `RingGesture`): each writes the shape's
// ring (`../ring-edit.ts`) and the partner's answering place (`../mirror-map.ts`). A moved point, handle, radius or
// control point makes the answering point its mirror image exactly; a bent side, an added or deleted point or a reshape
// is repeated on the partner through the map; on a shape that is its own partner the answering place is in its own
// ring, and axis points stay on the axis.

import type { Axis } from "../axis";
import { axisMirror } from "../axis";
import { answerPoint, answerSide, answerWhich, imageOf, localScale, type Answer } from "../mirror-map";
import {
  bendSide,
  deletePoints,
  isRefused,
  movePoints,
  readRing,
  reshape,
  setRadius,
  splitCorner,
  straightenSide,
  splitSide,
  toggleKind,
  unchanged,
  writeRing,
  type Edited,
  type EditOut,
  type EditPoint,
  type Pt,
  type Which,
  moveHandle,
} from "../ring-edit";
import { movedControl, runAt } from "../runs";
import type { RingGesture } from "./mirrored";

/** Point `j` of `points` replaced by the mirror image of `p` (the answer's way round): none where `j` is not a
 *  point. */
function withImage(points: readonly EditPoint[], j: number, p: EditPoint, a: Answer, axis: Axis): Edited | null {
  if (j < 0 || j >= points.length) return null;
  const image = imageOf(p, axis, a.reversed);
  const out = points.slice();
  out[j] = { ...image, r: p.r > 0 ? p.r * localScale(axis, p.at) : 0 };
  return { ...unchanged(points), points: out };
}

/** The answering points of `indices` on a ring of `n` points, through `at`. */
function answering(a: Answer, indices: readonly number[], n: number, at: (i: number) => number): number[] {
  return indices.map((i) => at(answerPoint(a, i, n)));
}

/** **Drag points**: the points `indices` moved by `d` from `from`; on a shape that is its own partner (`self`), axis
 *  points kept on the axis. */
export function movePointsGesture(
  indices: readonly number[],
  from: readonly EditPoint[],
  d: Pt,
  self: { readonly axis: Axis; readonly answer: Answer } | null,
): RingGesture {
  const n = from.length;
  // a point that answers itself slides along the axis: its step halved with its mirrored step
  const step = (i: number): Pt => {
    if (self === null || answerPoint(self.answer, i, n) !== i) return d;
    const p = from[i]?.at ?? [0, 0];
    const q = axisMirror(self.axis, [p[0] + d[0], p[1] + d[1]]);
    return [(p[0] + d[0] + q[0]) / 2 - p[0], (p[1] + d[1] + q[1]) / 2 - p[1]];
  };
  return {
    own: (points) => {
      let e = unchanged(points);
      for (const i of indices) e = { ...e, points: movePoints(e.points, [i], step(i)).points };
      return e;
    },
    answer: (points, a, axis, at, own, mine) => {
      let e: Edited = unchanged(points);
      for (const i of indices) {
        const j = answerPoint(a, i, n);
        // on a shape its own partner: a point on the axis, or both sides touched (each as the person moved it)
        if (mine && (j === i || indices.includes(j))) continue;
        const moved = own.points[own.map[i] ?? -1];
        if (moved === undefined) continue;
        const done = withImage(e.points, at(j), moved, a, axis);
        if (done !== null) e = done;
      }
      return e;
    },
  };
}

/** **Drag a handle**: point `i`'s handle `which` to `tip` (Shift: 15° steps); the answering handle its image. */
export function moveHandleGesture(i: number, which: Which, tip: Pt, shift: boolean, n: number): RingGesture {
  return {
    own: (points) => moveHandle(points, i, which, tip, shift),
    answer: (points, a, axis, at, own, mine) => {
      const j = answerPoint(a, i, n);
      if (mine && j === i) {
        // a point on the axis of a shape that is its own partner: its other handle the dragged one's image
        const p = own.points[own.map[i] ?? -1];
        if (p === undefined) return null;
        const other = answerWhich(a, which);
        const tipAt = axisMirror(axis, [p.at[0] + p[which][0], p.at[1] + p[which][1]]);
        return moveHandle(points, at(i), other, tipAt, false);
      }
      const p = own.points[own.map[i] ?? -1];
      return p === undefined ? null : withImage(points, at(j), p, a, axis);
    },
  };
}

/** **Drag a side**: bent at `t` so the grabbed spot follows the pointer; the answering side at its answering
 *  parameter to the pointer's image. */
export function bendGesture(side: number, t: number, to: Pt, n: number): RingGesture {
  return {
    own: (points) => bendSide(points, side, t, to),
    answer: (points, a, axis, at, _own, mine) => {
      const s = answerSide(a, side, t, n);
      if (mine && s.side === side) return null;
      return bendSide(points, at(s.side), s.t, axisMirror(axis, to));
    },
  };
}

/** **Drag ◎, `[` `]`**: the corners `indices` each given the radius `r(i, points)` (capped, toward zero); the
 *  answering corners their radii scaled by the map. */
export function radiusGesture(
  indices: readonly number[],
  r: (i: number, points: readonly EditPoint[]) => number,
  n: number,
): RingGesture {
  return {
    own: (points) => {
      let e: Edited = unchanged(points);
      for (const i of indices) {
        const done = setRadius(e.points, i, r(i, points));
        if (isRefused(done)) return done;
        e = { ...e, points: done.points };
      }
      return e;
    },
    answer: (points, a, axis, at, own, mine) => {
      let e: Edited = unchanged(points);
      for (const i of indices) {
        const j = answerPoint(a, i, n);
        if (mine && (j === i || indices.includes(j))) continue;
        const p = own.points[own.map[i] ?? -1];
        if (p === undefined) continue;
        const done = setRadius(e.points, at(j), p.r * localScale(axis, p.at));
        if (!isRefused(done)) e = { ...e, points: done.points };
      }
      return e;
    },
  };
}

/** **Double-click a point**: point `i` turned smooth or a corner; the answering point turned the same way. */
export function toggleGesture(i: number, n: number): RingGesture {
  return {
    own: (points) => toggleKind(points, i),
    answer: (points, a, _axis, at, _own, mine) => {
      const j = answerPoint(a, i, n);
      return mine && j === i ? null : toggleKind(points, at(j));
    },
  };
}

/** How near a side's middle a point added on a side that is its own mirror image stays one point (on the axis),
 *  rather than a pair at t and 1 − t. */
export const ONE_ON_AXIS = 0.02;

/** **Double-click a side**: a point added at `t`, and on the answering side at its parameter; a side that is its own
 *  mirror image takes a pair at `t` and `1 − t`, or one point within [`ONE_ON_AXIS`] of its middle. */
export function splitGesture(side: number, t: number, n: number): RingGesture {
  return {
    own: (points) => splitSide(points, side, t),
    answer: (points, a, _axis, at, _own, mine) => {
      const s = answerSide(a, side, t, n);
      if (!(mine && s.side === side)) return splitSide(points, at(s.side), s.t);
      if (Math.abs(t - 0.5) <= ONE_ON_AXIS) return null;
      // the side is two now, split at t: 1 − t lies on the one after the new point, or on the one before it
      const u = 1 - t;
      const first = at(side);
      return u > t ? splitSide(points, first + 1, (u - t) / (1 - t)) : splitSide(points, first, u / t);
    },
  };
}

/** **Double-click a rounded corner's arc**: the corner written as its tangent points and the arc split at `t`; the
 *  answering corner's arc at its answering parameter. */
export function splitCornerGesture(i: number, t: number, n: number): RingGesture {
  return {
    own: (points) => splitCorner(points, i, t),
    answer: (points, a, _axis, at, _own, mine) => {
      const j = answerPoint(a, i, n);
      if (mine && j === i) return null;
      return splitCorner(points, at(j), a.reversed ? 1 - t : t);
    },
  };
}

/** **Delete**: the points `indices` deleted; on a shape that is its own partner their answering points with them
 *  (`self`), on a partner its answering points. */
export function deleteGesture(indices: readonly number[], n: number, self: Answer | null): RingGesture {
  const all = self === null ? indices : [...new Set([...indices, ...indices.map((i) => answerPoint(self, i, n))])];
  return {
    own: (points) => deletePoints(points, all),
    answer: (points, a, _axis, at, _own, mine) =>
      mine || self !== null ? null : deletePoints(points, answering(a, indices, n, at)),
  };
}

/** **Drag a control point** of a fair curve: the control standing over point `i` moved to `to`, its run rewritten;
 *  the answering control moved to its image. Refused where none moves there. */
export function controlGesture(i: number, to: Pt, n: number): RingGesture {
  const moved = (points: readonly EditPoint[], k: number, at: Pt): EditOut => {
    const ring = writeRing(points);
    const run = runAt(ring, k);
    const next = run === undefined ? null : movedControl(ring, run.run, run.k, at);
    return next === null
      ? { refused: "No control point moves there" }
      : { ...unchanged(points), points: readRing(next) };
  };
  return {
    own: (points) => moved(points, i, to),
    answer: (points, a, axis, at, _own, mine) => {
      const j = answerPoint(a, i, n);
      if (mine && j === i) return null;
      const done = moved(points, at(j), axisMirror(axis, to));
      return isRefused(done) ? null : done;
    },
  };
}

/** **Reshape (W)**: the stretch grabbed at `t` along the side leaving point `side` moved by `d`, falling off within
 *  `reach`; the answering stretch by the mirrored step, its reach scaled by the map. */
export function reshapeGesture(side: number, t: number, d: Pt, reach: number, spot: Pt, n: number): RingGesture {
  return {
    own: (points) => reshape(points, side, t, d, reach),
    answer: (points, a, axis, at, _own, mine) => {
      const s = answerSide(a, side, t, n);
      if (mine && s.side === side) return null;
      const p = axisMirror(axis, spot);
      const q = axisMirror(axis, [spot[0] + d[0], spot[1] + d[1]]);
      return reshape(points, at(s.side), s.t, [q[0] - p[0], q[1] - p[1]], reach * localScale(axis, spot));
    },
  };
}

/** **Shift+L**: the sides leaving the points `sides` straight again; the answering sides too. */
export function straightenGesture(sides: readonly number[], n: number): RingGesture {
  return {
    own: (points) => {
      let e: Edited = unchanged(points);
      for (const i of sides) e = { ...e, points: straightenSide(e.points, i).points };
      return e;
    },
    answer: (points, a, _axis, at, _own, mine) => {
      let e: Edited = unchanged(points);
      for (const i of sides) {
        const s = answerSide(a, i, 0.5, n).side;
        if (mine && sides.includes(s)) continue;
        e = { ...e, points: straightenSide(e.points, at(s)).points };
      }
      return e;
    },
  };
}
