// SPDX-License-Identifier: MPL-2.0
// The bench's copy of the maker's ring (tools/measure/ngfxe-bench/js/maker-ring.mjs) held to this package's
// (src/maker-ring.ts): the bench serves its page and worker as plain files a browser opens unbuilt (an iPhone's
// Safari, `cargo xtask bench --wasm`'s folder) and runs them in place under Node and Bun, so it keeps the ring as
// JavaScript; this holds that JavaScript to the TypeScript with its types stripped (Node's own stripping), its
// comments and layout aside -- the same code, statement for statement. A change to the ring is made in both, or
// this fails.

import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";

import { describe, expect, it } from "vitest";

const CORE = new URL("../src/maker-ring.ts", import.meta.url);
const BENCH = new URL("../../../../../../tools/measure/ngfxe-bench/js/maker-ring.mjs", import.meta.url);

/** A module's code without its comments and its layout: its tokens, one space where two words meet. */
function code(text: string): string {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/\/\/[^\n]*/g, " ")
    .replace(/\s+/g, " ")
    .replace(/ ?([^\w$ ]) ?/g, "$1")
    .trim();
}

describe("the bench's maker ring", () => {
  it("is this package's, its types stripped", () => {
    const core = code(stripTypeScriptTypes(readFileSync(CORE, "utf8")));
    const bench = code(readFileSync(BENCH, "utf8"));
    expect(core.length).toBeGreaterThan(1000);
    expect(bench).toBe(core);
  });

  it("would see a changed statement", () => {
    const bench = readFileSync(BENCH, "utf8");
    expect(code(bench.replace("const HEAD = 16;", "const HEAD = 32;"))).not.toBe(code(bench));
  });
});
