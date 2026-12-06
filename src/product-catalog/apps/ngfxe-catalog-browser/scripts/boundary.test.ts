// SPDX-License-Identifier: MPL-2.0
// The server's boundary: what it refuses in a made tree, and that the app's own tree holds.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import { checkBoundary } from "./boundary.mjs";

const made: string[] = [];

afterAll(() => {
  for (const dir of made) rmSync(dir, { recursive: true, force: true });
});

/** A tree of the given files (path to text) in a temporary folder. */
function tree(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), "ngfxe-catalog-boundary-"));
  made.push(root);
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

describe("the server's boundary", () => {
  it("refuses the server a page module, the model a package, and the page the server", () => {
    const root = tree({
      "server/a.ts": 'import { x } from "../src/features/x.tsx";\n',
      "src/features/x.tsx": "export const x = 1;\n",
      "src/model/a.ts": 'import { useState } from "react";\n',
      "src/app/b.ts": 'import { c } from "../../server/c.ts";\n',
      "server/c.ts": "export const c = 1;\n",
    });
    const { problems } = checkBoundary(root, []);
    expect(problems.map(([kind = "", file = ""]) => `${kind} ${file}`).sort()).toEqual([
      "boundary server/a.ts",
      "package src/model/a.ts",
      "server src/app/b.ts",
    ]);
  });

  it("lets the server take Node's modules, its own and the model's, and a package's types", () => {
    const root = tree({
      "server/main.ts": [
        'import { join } from "node:path";',
        'import type { Plugin } from "vite";',
        'import { config } from "./config.ts";',
        'import { a } from "../src/model/a.ts";',
        "",
      ].join("\n"),
      "server/config.ts": "export const config = 1;\n",
      "src/model/a.ts": 'import type { Row } from "./wire.ts";\nexport const a = 1;\n',
      "src/model/wire.ts": "export type Row = object;\n",
      "src/model/a.test.ts": 'import { describe } from "vitest";\nimport { x } from "../features/x.tsx";\n',
    });
    expect(checkBoundary(root, []).problems).toEqual([]);
  });

  it("wants a model module by its .ts path, inside the model", () => {
    const root = tree({
      "src/model/a.ts": 'import { b } from "./b";\nimport { c } from "../store/c.ts";\n',
      "src/model/b.ts": "export const b = 1;\n",
      "src/store/c.ts": "export const c = 1;\n",
      "server/main.ts": 'import { b } from "../src/model/b";\n',
    });
    expect(
      checkBoundary(root, [])
        .problems.map(([kind = "", file = "", what = ""]) => `${kind} ${file} ${what.split(":")[0] ?? ""}`)
        .sort(),
    ).toEqual([
      "boundary src/model/a.ts ../store/c.ts",
      "path server/main.ts ../src/model/b",
      "path src/model/a.ts ./b",
    ]);
  });

  it("names an exception that no import needs", () => {
    const root = tree({ "server/main.ts": 'import { join } from "node:path";\n' });
    expect(checkBoundary(root, [{ from: "server/main.ts", to: "vite", why: "" }]).problems).toEqual([
      ["exception", "server/main.ts", "the exception for vite is no longer needed: remove it"],
    ]);
  });

  it("holds in the app's own tree", () => {
    const { files, problems } = checkBoundary(join(import.meta.dirname, ".."));
    expect(problems).toEqual([]);
    expect(files).toBeGreaterThan(100);
  });
});
