// SPDX-License-Identifier: MPL-2.0
// Tests of `./editor-checks.mjs`'s arithmetic: WCAG contrast of two colours; a mark's score against the picture round
// it (a blue point with dark and light casings stands out on any picture, the same point bare is lost on blue, a
// translucent mark blends with what it covers); the picture read round a box at the shot's scale; boxes that meet and
// boxes within; a radius dot too near its corner's mark; two pictures compared pixel by pixel.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  boxesMeet,
  boxWithin,
  contrast,
  imagesApart,
  luminance,
  markScore,
  radiusTooNear,
  samplesOf,
} from "./editor-checks.mjs";

const BLUE = [56, 132, 232, 255];
const RIM_DARK = [20, 20, 20, 255];
const RIM_LIGHT = [250, 250, 250, 255];

test("WCAG's contrast: black on white 21:1, a colour on itself 1:1", () => {
  assert.equal(Math.round(contrast([0, 0, 0], [255, 255, 255]) * 100) / 100, 21);
  assert.equal(contrast([120, 30, 200], [120, 30, 200]), 1);
  assert.ok(Math.abs(luminance([255, 255, 255]) - 1) < 1e-12);
});

test("a cased point stands on any picture; the same point bare is lost on a blue one", () => {
  const pictures = {
    "rh-20 pink": [[226, 170, 186]],
    "rm-37 blue": [[40, 70, 140]],
    "nhl-4jx green": [[40, 110, 70]],
    "a grey of the middle": [[118, 118, 118]],
    white: [[255, 255, 255]],
    black: [[0, 0, 0]],
  };
  for (const [what, samples] of Object.entries(pictures))
    assert.ok(markScore([BLUE, RIM_DARK, RIM_LIGHT], samples).score >= 3, `cased on ${what}`);
  assert.ok(markScore([BLUE], [[52, 120, 220]]).score < 1.2, "bare on blue");
});

test("a mark's score is the tenth worst of its samples, and names the worst", () => {
  // nine samples in ten white, one black: a black mark scores at the white's 21:1, the black its worst
  const samples = [...Array(9).fill([255, 255, 255]), [0, 0, 0]];
  const s = markScore([[0, 0, 0, 255]], samples);
  assert.ok(s.score > 20);
  assert.deepEqual(s.worst, [0, 0, 0]);
  // a half-transparent white over black: what shows is grey, not white
  const half = markScore([[255, 255, 255, 128]], [[0, 0, 0]]);
  assert.ok(half.score > 4 && half.score < 6, `half white over black: ${String(half.score)}`);
  // a fully transparent mark scores 1
  assert.equal(markScore([[255, 0, 0, 0]], [[0, 0, 0]]).score, 1);
});

test("the picture is read over a box and round it, at the shot's scale", () => {
  // a 10 × 10 picture, white with a black left half; a box of 2 × 2 CSS px at (4, 4), 1 px round it, at 1×
  const img = { w: 10, h: 10, px: Buffer.alloc(400) };
  for (let i = 0; i < 100; i++) img.px.fill(i % 10 < 5 ? 0 : 255, i * 4, i * 4 + 3);
  const s = samplesOf(img, [4, 4, 2, 2], 1, 1);
  assert.equal(s.length, 16);
  assert.equal(s.filter((c) => c[0] === 0).length, 8);
  // at 2× the same box reads the same place, its pixels twice as many each way
  assert.equal(samplesOf(img, [1, 1, 1, 1], 2, 0).length, 4);
});

test("boxes meet past half a pixel; a box lies within another within half a pixel", () => {
  assert.ok(boxesMeet([0, 0, 10, 10], [9, 9, 10, 10]));
  assert.ok(!boxesMeet([0, 0, 10, 10], [10, 0, 10, 10]));
  assert.ok(boxWithin([0.2, 0, 10, 10], [0, 0, 10.5, 10]));
  assert.ok(!boxWithin([-2, 0, 10, 10], [0, 0, 20, 20]));
});

test("a radius dot nearer its corner's mark than 20 px is said, with the gap", () => {
  const marks = [
    { id: "point:2", role: "point", of: "key:0", pair: "2", x: 100, y: 100 },
    { id: "radius:2", role: "radius", of: "key:0", pair: "2", x: 108, y: 108 },
    { id: "point:3", role: "point", of: "key:0", pair: "3", x: 200, y: 100 },
    { id: "radius:3", role: "radius", of: "key:0", pair: "3", x: 214, y: 115 },
  ];
  const near = radiusTooNear(marks);
  assert.equal(near.length, 1);
  assert.equal(near[0].dot, "radius:2");
  assert.equal(near[0].of, "key:0");
  assert.ok(Math.abs(near[0].gap - Math.hypot(8, 8)) < 1e-9);
});

test("two pictures compared pixel by pixel: the pixels apart counted, with their box", () => {
  const a = { w: 4, h: 4, px: Buffer.alloc(64, 255) };
  const b = { w: 4, h: 4, px: Buffer.from(a.px) };
  assert.deepEqual(imagesApart(a, b), { count: 0, box: null });
  b.px.fill(0, (1 * 4 + 2) * 4, (1 * 4 + 2) * 4 + 3);
  assert.deepEqual(imagesApart(a, b), { count: 1, box: [2, 1, 1, 1] });
  // a change under the threshold is no difference
  const c = { w: 4, h: 4, px: Buffer.from(a.px) };
  c.px[0] = 250;
  assert.equal(imagesApart(a, c).count, 0);
  assert.equal(imagesApart(a, { w: 2, h: 2, px: Buffer.alloc(16) }).count, 16);
});
