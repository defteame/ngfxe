// SPDX-License-Identifier: MPL-2.0
// Tests of the pictures' comparison (`./png-diff.mjs`): a moved pixel counted past the threshold and drawn red, one
// under it left alone, an anti-aliased edge's move drawn yellow and not counted, masked pixels left out, pictures of
// two sizes refused, and the threshold under which a comparison would differ.
import assert from "node:assert/strict";
import { test } from "node:test";

import { MAX_DELTA, delta, differsBelow, pixelDiff } from "./png-diff.mjs";

/** A `w` × `h` picture of one grey, `at(x, y)` giving another where it says. */
function picture(w, h, grey, at = () => null) {
  const px = Buffer.alloc(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const g = at(x, y) ?? grey;
      px.set([g, g, g, 255], (y * w + x) * 4);
    }
  return { w, h, px };
}

test("a colour's distance from itself is none, and black's from white within the largest", () => {
  const black = Buffer.from([0, 0, 0, 255]);
  const white = Buffer.from([255, 255, 255, 255]);
  const d = delta(black, 0, white, 0);
  assert.ok(d > 0.9 * MAX_DELTA && d <= MAX_DELTA);
  assert.equal(delta(black, 0, black, 0), 0);
});

test("a pixel moved past the threshold is counted and drawn red; one under it is not", () => {
  const a = picture(8, 8, 200);
  const far = picture(8, 8, 200, (x, y) => (x === 4 && y === 4 ? 20 : null));
  const near = picture(8, 8, 200, (x, y) => (x === 4 && y === 4 ? 198 : null));
  const d = pixelDiff(a, far);
  assert.equal(d.n, 1);
  assert.equal(d.aa, 0);
  assert.deepEqual([...d.out.subarray((4 * 8 + 4) * 4, (4 * 8 + 4) * 4 + 3)], [255, 0, 0]);
  assert.equal(pixelDiff(a, near).n, 0);
  assert.equal(pixelDiff(a, near).moves.length, 1);
});

test("an anti-aliased edge's pixel that moves is drawn yellow and not counted", () => {
  // a dark left half and a light right half; the edge's middle pixel between them changes its grey
  const edge = (mid) => (x) => (x < 4 ? 0 : x > 4 ? 255 : mid);
  const a = picture(9, 5, 0, (x) => edge(100)(x));
  const c = picture(9, 5, 0, (x) => edge(160)(x));
  const d = pixelDiff(a, c);
  assert.equal(d.n, 0);
  assert.equal(d.aa, 5);
  assert.deepEqual([...d.out.subarray((2 * 9 + 4) * 4, (2 * 9 + 4) * 4 + 3)], [255, 200, 0]);
});

test("masked pixels are left out", () => {
  const a = picture(4, 4, 255);
  const c = picture(4, 4, 0);
  assert.equal(pixelDiff(a, c, { masked: (x) => x < 2 }).n, 8);
});

test("pictures of two sizes are refused", () => {
  assert.throws(() => pixelDiff(picture(2, 2, 0), picture(3, 2, 0)), /2×2 against 3×2/);
});

test("differsBelow is the threshold past the pixels allowed, null where few moved", () => {
  const moves = [MAX_DELTA * 0.04, MAX_DELTA * 0.01, MAX_DELTA * 0.09];
  assert.equal(differsBelow(moves, 0), 0.3);
  assert.equal(differsBelow(moves, 1), 0.2);
  assert.equal(differsBelow(moves, 3), null);
});
