// SPDX-License-Identifier: MPL-2.0
// The workspace's home rules (../lint/homes.mjs) on a few lines each: what each refuses, and what it lets through.
import assert from "node:assert/strict";
import { test } from "node:test";

import { Linter } from "eslint";

import { homesPlugin, storageGlobals } from "../lint/homes.mjs";

const config = [
  {
    plugins: { ngfxe: homesPlugin },
    languageOptions: { ecmaVersion: 2024, sourceType: "module", globals: { window: "readonly", process: "readonly" } },
    rules: {
      "ngfxe/storage-home": "error",
      "ngfxe/error-text": "error",
      "ngfxe/parse-args": "error",
      "ngfxe/frame-home": "error",
      "no-restricted-globals": ["error", ...storageGlobals],
    },
  },
];

/** The rules a line breaks, in order. */
const broken = (code) => new Linter().verify(code, config, "x.mjs").map((m) => m.ruleId);

test("the page's storage only through the kit", () => {
  assert.deepEqual(broken("window.localStorage.getItem('k');"), ["ngfxe/storage-home"]);
  assert.deepEqual(broken("win.sessionStorage.clear();"), ["ngfxe/storage-home"]);
  assert.deepEqual(broken("localStorage.setItem('k', 'v');"), ["no-restricted-globals"]);
  assert.deepEqual(broken("const s = storageOf(() => host.localStorage);"), []);
  assert.deepEqual(broken("const t = { localStorage: 1 }; t.other;"), []);
});

test("a thrown value's words through errorText", () => {
  assert.deepEqual(broken("const w = e instanceof Error ? e.message : String(e);"), ["ngfxe/error-text"]);
  assert.deepEqual(broken("const w = String(e instanceof Error ? e.stack : e);"), ["ngfxe/error-text"]);
  assert.deepEqual(broken("const abort = e instanceof Error && e.name === 'AbortError';"), []);
  assert.deepEqual(broken("const w = e instanceof TypeError ? 1 : 2;"), []);
});

test("a command line through parseArgs", () => {
  assert.deepEqual(broken("if (process.argv.includes('--check')) {}"), ["ngfxe/parse-args"]);
  assert.deepEqual(broken("const i = argv.indexOf('--name');"), ["ngfxe/parse-args"]);
  assert.deepEqual(broken("const dist = process.argv[2];"), []);
  assert.deepEqual(broken("const k = keys.indexOf('--name');"), []);
});

test("boxes, points, safe areas and the window's lengths through the page's frame", () => {
  const frame = ["ngfxe/frame-home"];
  assert.deepEqual(broken("const r = el.getBoundingClientRect();"), frame);
  assert.deepEqual(broken("const r = el?.getBoundingClientRect().width;"), frame);
  assert.deepEqual(broken("const x = e.clientX - 1;"), frame);
  assert.deepEqual(broken("const { clientX: x } = e;"), frame);
  assert.deepEqual(broken("const w = window.innerWidth;"), frame);
  assert.deepEqual(broken("const c = 'pb-[env(safe-area-inset-bottom,0px)]';"), frame);
  assert.deepEqual(broken("const c = `calc(${bar} + env(safe-area-inset-left, 0px))`;"), frame);
  assert.deepEqual(broken("const c = 'max-h-[calc(100dvh-2rem)]';"), frame);
  assert.deepEqual(broken("const s = { maxWidth: 'min(320px,90vw)' };"), frame);
  assert.deepEqual(broken("const r = boxOf(el); const { x, y } = pointOf(e);"), []);
  // a point made, not read; an element's own size; words that only look like a length
  assert.deepEqual(broken("fire(new PointerEvent('pointerdown', { clientX: 4, clientY: 5 }));"), []);
  assert.deepEqual(broken("const w = el.clientWidth;"), []);
  assert.deepEqual(broken("const c = 'max-h-[calc(var(--view-h)-2rem)] text-sm v2vh';"), []);
});
