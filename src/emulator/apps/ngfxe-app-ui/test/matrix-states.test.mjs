// SPDX-License-Identifier: MPL-2.0
// Tests of `./matrix-states.mjs`'s pictures and names: a strip's cells side by side, an empty cell left clear, cells
// of two sizes refused; a sheet's tiles in rows no wider than its width, each where `at` says; the strips' state names
// short, plain and one of a kind; one control marked for a strip of a page's own.
import assert from "node:assert/strict";
import { test } from "node:test";

import { CELLS, MARK_ONE, sheet, slug, strip, stripNames, WALK } from "./matrix-states.mjs";

/** A `w` × `h` picture of one RGBA colour. */
function solid(w, h, rgba) {
  const px = Buffer.alloc(w * h * 4);
  for (let i = 0; i < w * h; i++) px.set(rgba, i * 4);
  return { w, h, px };
}
const pixel = (img, x, y) => [...img.px.subarray((y * img.w + x) * 4, (y * img.w + x) * 4 + 4)];

test("a strip's cells stand side by side, `gap` apart, an empty cell left clear", () => {
  const s = strip([solid(3, 2, [255, 0, 0, 255]), null, solid(3, 2, [0, 0, 255, 255])], 2);
  assert.deepEqual([s.w, s.h], [3 * 3 + 2 * 2, 2]);
  assert.deepEqual(pixel(s, 0, 0), [255, 0, 0, 255]);
  assert.deepEqual(pixel(s, 3, 1), [0, 0, 0, 0]);
  assert.deepEqual(pixel(s, 6, 0), [0, 0, 0, 0]);
  assert.deepEqual(pixel(s, 10, 1), [0, 0, 255, 255]);
});

test("a strip of cells of two sizes, or of none, is refused", () => {
  assert.throws(() => strip([solid(3, 2, [0, 0, 0, 255]), solid(2, 2, [0, 0, 0, 255])]), /two sizes/);
  assert.throws(() => strip([null, null]), /no picture/);
});

test("a sheet's tiles fill rows no wider than its width, a wider tile alone on its row", () => {
  const tiles = [
    solid(4, 2, [1, 1, 1, 255]),
    solid(4, 3, [2, 2, 2, 255]),
    solid(4, 1, [3, 3, 3, 255]),
    solid(12, 2, [4, 4, 4, 255]),
  ];
  const s = sheet(tiles, 10, 1);
  assert.deepEqual(s.at, [
    { x: 0, y: 0 },
    { x: 5, y: 0 },
    { x: 0, y: 4 },
    { x: 0, y: 6 },
  ]);
  assert.deepEqual([s.w, s.h], [12, 8]);
  assert.deepEqual(pixel(s, 5, 2), [2, 2, 2, 255]);
  assert.deepEqual(pixel(s, 11, 7), [4, 4, 4, 255]);
  assert.deepEqual(pixel(s, 4, 0), [0, 0, 0, 0]);
});

test("a sheet of no tiles is one clear pixel", () => {
  const s = sheet([]);
  assert.deepEqual([s.w, s.h, s.at], [1, 1, []]);
});

test("names are plain words, cut short, a figure after one met before", () => {
  assert.equal(slug("Delete phone instance…"), "delete-phone-instance");
  assert.equal(slug("Ünïcode Ç"), "unicode-c");
  assert.equal(slug(""), "x");
  assert.equal(slug("a".repeat(40)).length, 28);
  const names = stripNames([
    { board: "compact", slot: "button", label: "Start" },
    { board: "compact", slot: "button", label: "Start" },
    { board: "chrome-desktop", slot: "menubar-trigger", label: "Phone" },
  ]);
  assert.deepEqual(names, [
    "ks-compact-button-start",
    "ks-compact-button-start-2",
    "ks-chrome-desktop-menubar-trigger-phone",
  ]);
});

test("the cells and the walked states are as the matrix names them", () => {
  assert.deepEqual(CELLS, ["rest", "hover", "focus-key", "focus-pointer", "pressed"]);
  assert.equal(WALK.size, 10);
  assert.ok(WALK.has("new-phone") && WALK.has("phone-config-looks"));
});

test("one control marked for its strip: the first shown whose words hold the text, an earlier mark taken off", () => {
  /** An element of a page, as far as the mark reads one. */
  const made = (words, { size = 10, field = false, mark = null } = {}) => {
    const attrs = new Map(mark === null ? [] : [["data-strip", mark]]);
    return {
      attrs,
      textContent: words,
      labels: null,
      getBoundingClientRect: () => ({ width: size, height: size }),
      getAttribute: (a) => attrs.get(a) ?? null,
      setAttribute: (a, v) => attrs.set(a, v),
      removeAttribute: (a) => attrs.delete(a),
      // the field's selector names inputs; the chosen tab's does not
      matches: (sel) => field && sel.startsWith("input"),
    };
  };
  const earlier = made("Earlier", { mark: "0" });
  const hidden = made("Go on", { size: 0 });
  const go = made("  Go   on ", { field: true });
  const document = {
    querySelectorAll: (sel) => (sel === "[data-strip]" ? [earlier] : [hidden, made("Stop"), go]),
  };
  const mark = (text) => new Function("document", `return ${MARK_ONE("data-strip", 0, "button", text)}`)(document);
  assert.deepEqual(mark("Go"), { label: "Go on", field: true, chosen: false });
  assert.equal(go.attrs.get("data-strip"), "0");
  assert.equal(earlier.attrs.has("data-strip"), false);
  assert.equal(mark("Nothing here"), null);
});
