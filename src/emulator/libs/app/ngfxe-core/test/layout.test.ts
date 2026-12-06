// SPDX-License-Identifier: MPL-2.0
// The package's modules as a page loads them: `@ngfxe/core/mock` is a module graph of its own that carries no client of
// a real core (a page that asks for the mock downloads the mock alone), the index carries no mock, and `src/` holds no
// module that runs only under Node (the Node core the repository's tests start is theirs, in `test/`).

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

import { describe, expect, it } from "vitest";

const pkg = resolve(import.meta.dirname, "..");

/** The relative modules a module imports, statically or on demand, resolved to their files (`.ts` alone: the JSON
 *  and the wasm glue are no module of this graph). */
function importsOf(file: string): string[] {
  const text = readFileSync(file, "utf8");
  const out: string[] = [];
  for (const m of text.matchAll(/(?:\bfrom\s+|\bimport\s*\(\s*|^\s*import\s+)"(\.{1,2}\/[^"]+\.ts)"/gm)) {
    const spec = m[1];
    if (spec !== undefined) out.push(resolve(dirname(file), spec));
  }
  return out;
}

/** Every module `entry` reaches, by the package's paths (`src/…`). */
function graphOf(entry: string): Set<string> {
  const seen = new Set<string>();
  const todo = [resolve(pkg, entry)];
  for (let f = todo.pop(); f !== undefined; f = todo.pop()) {
    const name = relative(pkg, f).replaceAll("\\", "/");
    if (seen.has(name)) continue;
    seen.add(name);
    todo.push(...importsOf(f));
  }
  return seen;
}

/** The module an export of the package's `package.json` names. */
function exported(path: string): string {
  const manifest = JSON.parse(readFileSync(join(pkg, "package.json"), "utf8")) as { exports: Record<string, string> };
  const target = manifest.exports[path];
  if (target === undefined) throw new Error(`package.json exports no ${path}`);
  return target;
}

/** Every `.ts` file under `dir`, by the package's paths. */
function tsUnder(dir: string): string[] {
  return readdirSync(join(pkg, dir), { recursive: true, encoding: "utf8" })
    .map((f) => `${dir}/${f.replaceAll("\\", "/")}`)
    .filter((f) => f.endsWith(".ts"));
}

describe("the package's layout", () => {
  it("gives the mock a module graph of its own, without the client of a real core", () => {
    const mock = graphOf(exported("./mock"));
    expect(mock.size).toBeGreaterThan(1);
    expect([...mock].filter((f) => f === "src/client.ts" || f.startsWith("src/factory/"))).toEqual([]);
  });

  it("keeps the mock out of the index's graph", () => {
    const index = graphOf(exported("."));
    expect([...index].filter((f) => f.startsWith("src/mock"))).toEqual([]);
  });

  it("keeps the modules that run only under Node out of src/", () => {
    const node = tsUnder("src").filter((f) =>
      /from\s+"node:|import\s*\(\s*"node:/.test(readFileSync(join(pkg, f), "utf8")),
    );
    expect(node).toEqual([]);
  });
});
