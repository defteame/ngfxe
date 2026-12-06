// SPDX-License-Identifier: MPL-2.0
// Tests of the dark-first check's judging (`./dark-first.mjs`): a frame's ground is the colour most of it takes, and a
// ground reads dark under 0.05 of luminance, light over 0.5; every surface of the build is listed, the ones that read
// a person's choice marked.
import assert from "node:assert/strict";
import { test } from "node:test";

import { SURFACES, groundOf, hexRgb, luminance, modeOf } from "./dark-first.mjs";

/** An RGBA frame `w` × `h` of `fill`, with `n` pixels of `other`. */
function frame(w, h, fill, other = null, n = 0) {
  const px = new Uint8Array(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    const c = i < n && other !== null ? other : fill;
    px.set([...c, 255], i * 4);
  }
  return { w, h, px };
}

test("a frame's ground is the colour most of it takes", () => {
  assert.deepEqual(groundOf(frame(10, 10, [14, 14, 14], [250, 250, 250], 30)), [14, 14, 14]);
  assert.deepEqual(groundOf(frame(10, 10, [14, 14, 14], [250, 250, 250], 70)), [250, 250, 250]);
});

test("the theme's grounds read as their modes, and the browser's own", () => {
  // the dark page, a card on it, Chrome's dark canvas
  for (const c of [
    [14, 14, 14],
    [22, 22, 22],
    [18, 18, 18],
  ])
    assert.equal(modeOf(c), "dark", String(c));
  // the light page, white
  for (const c of [
    [250, 250, 250],
    [255, 255, 255],
  ])
    assert.equal(modeOf(c), "light", String(c));
  assert.equal(modeOf([128, 128, 128]), "between");
  assert.ok(Math.abs(luminance([255, 255, 255]) - 1) < 1e-9);
  assert.equal(luminance([0, 0, 0]), 0);
});

test("a theme colour is read from its hex", () => {
  assert.deepEqual(hexRgb("#0e0e0e"), [14, 14, 14]);
  assert.deepEqual(hexRgb("#fff"), [255, 255, 255]);
  assert.equal(hexRgb("dark"), null);
});

test("every page of the build is a surface, the ones that read a choice marked", () => {
  const names = SURFACES.map((s) => s.name);
  for (const n of ["root", "app", "pass", "try", "studio", "site", "core", "catalog"]) assert.ok(names.includes(n), n);
  assert.deepEqual(
    SURFACES.filter((s) => s.choice).map((s) => s.name),
    ["app", "pass", "studio", "catalog"],
  );
});
