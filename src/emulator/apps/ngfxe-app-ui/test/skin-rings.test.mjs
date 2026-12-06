// SPDX-License-Identifier: MPL-2.0
// Tests of `./skin-rings.mjs` over outlines written in the format's text: a polygon clicked fast, a round LED written
// as a square whose radius is half its side, a key with an arched top and two rounded bottom corners; the smooth rule
// on four even points of a circle; a rounded corner written as its tangent points; a point's kink; the mirror's map; a
// view's outlines read from a /5 manifest and from a /4 one.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  gap,
  kinkDeg,
  mirrorOf,
  outlinesOf,
  pointOf,
  ringPath,
  ringSides,
  roundedCorner,
  smoothHandles,
  tangentPoints,
  viewOf,
} from "./skin-rings.mjs";

const near = (a, b, eps, what) =>
  assert.ok(Math.abs(a - b) <= eps, `${what}: ${String(a)} is not within ${String(eps)} of ${String(b)}`);

/** A cubic's point at `t`. */
const bez = (s, t) => {
  const m = 1 - t;
  const f = (k) => m * m * m * s.from[k] + 3 * m * m * t * s.c1[k] + 3 * m * t * t * s.c2[k] + t * t * t * s.to[k];
  return [f(0), f(1)];
};

test("each spelling of a point reads as its kind", () => {
  assert.deepEqual(pointOf([376, 32]), { at: [376, 32], in: null, out: null, r: 0, smooth: false, kind: "corner" });
  assert.equal(pointOf([227.05, 490.25, 4.09]).kind, "rounded");
  assert.equal(pointOf([227.05, 490.25, 4.09]).r, 4.09);
  assert.equal(pointOf({ at: [1, 2], in: [-1, 0], out: [2, 0], smooth: true }).kind, "smooth");
  assert.equal(pointOf({ at: [1, 2], out: [2, 0] }).kind, "curve");
  // a curve point with no handle is a corner, as a writer would spell it `[x, y]`
  assert.equal(pointOf({ at: [1, 2], smooth: true }).kind, "corner");
  assert.equal(pointOf({ at: [1, 2], in: [0, 0] }).kind, "corner");
});

test("a polygon clicked fast draws as its five straight sides", () => {
  const ring = [
    [376, 32],
    [446, 40],
    [452, 54],
    [444, 65],
    [372, 54],
  ];
  assert.equal(ringPath(ring), "M 376 32 L 446 40 L 452 54 L 444 65 L 372 54 L 376 32 Z");
});

test("a 20 px LED, a square whose radius is half its side, draws as a circle within 0.03 px", () => {
  const ring = [
    [421, 552, 10],
    [441, 552, 10],
    [441, 572, 10],
    [421, 572, 10],
  ];
  const corners = ringSides(ring).filter((s) => s.corner !== undefined);
  assert.equal(corners.length, 4);
  for (const s of corners)
    for (const t of [0, 0.25, 0.5, 0.75, 1]) near(gap(bez(s, t), [431, 562]), 10, 0.03, `corner ${String(s.corner)}`);
  // a quarter circle's handle: 0.5523 of its radius
  near(roundedCorner([421, 552], [441, 552], [441, 572], 10).h, 5.5228, 1e-4, "the handle's length");
});

test("an arched top beside two rounded corners: the arch a cubic, the corners each one cubic", () => {
  const ring = [{ at: [100, 40], out: [26.67, -8] }, { at: [180, 40], in: [-26.67, -8] }, [180, 80, 6], [100, 80, 6]];
  const sides = ringSides(ring);
  assert.deepEqual(
    sides.map((s) => (s.corner !== undefined ? `corner ${String(s.corner)}` : s.c1 ? "curve" : "line")),
    ["curve", "line", "corner 2", "line", "corner 3", "line"],
  );
  // the arch passes 6 px above its chord at its middle
  near(bez(sides[0], 0.5)[1], 34, 1e-9, "the arch's top");
  assert.match(ringPath(ring), /^M 100 40 C 126\.67 32 153\.33 32 180 40 L 180 74 C /);
});

test("the smooth rule on four even points of a circle gives the circle's handles", () => {
  const h = smoothHandles([0, -10], [10, 0], [0, 10]);
  near(h.out[0], 0, 1e-9, "out x");
  near(h.out[1], 5.5228, 1e-4, "out y");
  near(h.in[1], -5.5228, 1e-4, "in y");
  // three points in a line: a straight curve, its handles along the line
  const s = smoothHandles([0, 0], [10, 0], [20, 0]);
  near(s.out[1], 0, 1e-12, "straight");
  near(s.out[0], 10 / 3, 1e-9, "a third of the side");
});

test("a rounded corner written as its tangent points draws the same corner", () => {
  const [a, b] = tangentPoints([-10, 0], [0, 0], [0, 10], 4);
  assert.deepEqual(a.at, [-4, 0]);
  assert.deepEqual(b.at, [0, 4]);
  near(a.out[0], 2.2091, 1e-4, "its out-handle");
  near(b.in[1], -2.2091, 1e-4, "its in-handle");
});

test("a point's kink: in line, at a right angle, none without two handles", () => {
  near(kinkDeg({ at: [0, 0], in: [-1, 0], out: [2, 0] }), 0, 1e-9, "in line");
  near(kinkDeg({ at: [0, 0], in: [-1, 0], out: [0, 1] }), 90, 1e-9, "a right angle");
  assert.equal(kinkDeg([0, 0]), null);
});

test("the mirror across an upright axis maps a position and a handle", () => {
  const m = mirrorOf([300, 0], [300, 100]);
  assert.deepEqual(m.at([310, 5]), [290, 5]);
  assert.deepEqual(m.offset([3, 2]), [-3, 2]);
});

test("a view's outlines read alike from /5 and from /4", () => {
  const five = {
    schema: "ngfxe.skin/5",
    looks: [
      {
        id: "grey",
        views: [
          {
            side: "front",
            pose: "open",
            keys: [
              {
                key: "1",
                outline: [
                  [0, 0],
                  [10, 0],
                  [10, 10],
                ],
              },
            ],
          },
          {
            side: "back",
            pose: ["open", "closed"],
            moves: [
              {
                to: "open",
                outline: [
                  [0, 0],
                  [5, 0],
                  [5, 5],
                ],
              },
            ],
          },
        ],
      },
    ],
  };
  const front = viewOf(five, { pose: "open" });
  assert.equal(front.schema, 5);
  assert.deepEqual(
    outlinesOf(front.view).map((o) => [o.kind, o.name, o.d]),
    [["key", "1", "M 0 0 L 10 0 L 10 10 L 0 0 Z"]],
  );
  assert.equal(outlinesOf(viewOf(five, { side: "back", pose: "closed" }).view)[0].name, "open");
  const four = {
    skins: [{ views: [{ side: "front", keys: { outlines: [{ key: "5", path: "M 0 0 L 1 0 L 1 1 Z" }] } }] }],
  };
  const old = viewOf(four);
  assert.equal(old.schema, 4);
  assert.deepEqual(outlinesOf(old.view), [{ kind: "key", name: "5", ring: null, d: "M 0 0 L 1 0 L 1 1 Z" }]);
});
