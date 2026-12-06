// SPDX-License-Identifier: MPL-2.0
// The page's size check over a made build: what it counts, and a build over its budget refused.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

import { afterAll, describe, expect, it } from "vitest";

import { measure, visitOf } from "./size.mjs";

const made: string[] = [];

afterAll(() => {
  for (const dir of made) rmSync(dir, { recursive: true, force: true });
});

const MANIFEST = {
  "index.html": {
    file: "assets/index.js",
    isEntry: true,
    css: ["assets/index.css"],
    imports: ["_shared.js"],
    assets: ["assets/a.woff2"],
  },
  "_shared.js": { file: "assets/shared.js", css: ["assets/shared.css"] },
  "src/later.ts": { file: "assets/later.js", isDynamicEntry: true },
};

/** A build with the manifest above, each file `size` bytes of one letter. */
function build(size: number): string {
  const dist = mkdtempSync(join(tmpdir(), "ngfxe-catalog-size-"));
  made.push(dist);
  mkdirSync(join(dist, ".vite"));
  mkdirSync(join(dist, "assets"));
  writeFileSync(join(dist, ".vite", "manifest.json"), JSON.stringify(MANIFEST));
  for (const f of ["index.js", "index.css", "shared.js", "shared.css", "later.js", "a.woff2"])
    writeFileSync(join(dist, "assets", f), "x".repeat(size));
  return dist;
}

describe("the page's size", () => {
  it("counts the entry, its static imports and their CSS, not a chunk loaded on demand", () => {
    expect(visitOf(MANIFEST)).toEqual(["assets/index.css", "assets/index.js", "assets/shared.css", "assets/shared.js"]);
  });

  it("holds a build within its budget, and refuses one over it", () => {
    const dist = build(1000);
    const one = gzipSync("x".repeat(1000), { level: 9 }).length;
    const within = measure(dist, 4 * one);
    expect(within?.gzip).toBe(4 * one);
    expect(within?.fonts.map((f): unknown => f.file)).toEqual(["assets/a.woff2"]);
    expect(within?.ok).toBe(true);
    expect(measure(dist, 4 * one - 1)?.ok).toBe(false);
  });

  it("says when there is no build", () => {
    const dist = mkdtempSync(join(tmpdir(), "ngfxe-catalog-size-"));
    made.push(dist);
    expect(measure(dist)).toBeNull();
  });
});
