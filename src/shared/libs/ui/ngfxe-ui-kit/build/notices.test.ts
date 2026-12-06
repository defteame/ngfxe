// SPDX-License-Identifier: MPL-2.0
// @vitest-environment node
// The pages' notices: the packages a page is built from, followed through the lock as npm laid them out, and the
// rows of the packages with no licence file; what the build writes into the page (Vite's); the code of other
// projects in ngfxe's own packages, each file with its notice — the build refused where one keeps none — and
// shadcn/ui's in the kit credited so.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { afterAll, describe, expect, it } from "vitest";

import { noticeBlock, noticeRows, otherCode, otherLicence, renderNotices, shippedPackages, walk } from "./notices";

describe("the packages a page is built from", () => {
  const packages = {
    "": { dependencies: {} },
    "src/site": { dependencies: { "@ngfxe/kit": "0.1.0", a: "1.0.0" }, devDependencies: { vitest: "5.0.0" } },
    "src/kit": { dependencies: { b: "2.0.0" } },
    "node_modules/@ngfxe/kit": { resolved: "src/kit", link: true },
    "node_modules/a": { version: "1.0.0", license: "MIT", dependencies: { c: "^1" }, peerDependencies: { d: "*" } },
    "node_modules/a/node_modules/c": { version: "1.5.0", license: "ISC" },
    "node_modules/c": { version: "3.0.0", license: "MIT" },
    "node_modules/b": { version: "2.0.0", license: "Apache-2.0", optionalDependencies: { gone: "1" } },
    "node_modules/vitest": { version: "5.0.0", license: "MIT", dev: true },
  };

  it("follows the production dependencies, nested ones first, the workspace's own followed and not listed", () => {
    expect(shippedPackages(packages, ["src/site"])).toEqual([
      { path: "node_modules/a", name: "a", version: "1.0.0", licence: "MIT" },
      { path: "node_modules/b", name: "b", version: "2.0.0", licence: "Apache-2.0" },
      { path: "node_modules/a/node_modules/c", name: "c", version: "1.5.0", licence: "ISC" },
    ]);
  });

  it("refuses a dependency the lock does not hold", () => {
    expect(() => shippedPackages({ "src/x": { dependencies: { missing: "1" } } }, ["src/x"])).toThrow(/missing/);
  });

  it("follows the workspace's own packages it reaches, whose code the page carries", () => {
    expect(walk(packages, ["src/site"]).own).toEqual(["src/kit", "src/site"]);
  });
});

describe("the code of other projects in ngfxe's own packages", () => {
  const MIT = "Copyright (c) 2023 Someone\n\nPermission is hereby granted.";
  const fenced = (mark: string) => ["```text", ...MIT.split("\n"), "```"].map((l) => `${mark}${l}`.trimEnd());

  it("is a file whose SPDX expression is more than MPL-2.0, its notice its first text block naming a copyright", () => {
    const ts = [
      "// SPDX-License-Identifier: MPL-2.0 AND MIT",
      "// Another project's component, adapted.",
      "//",
      "// ```text",
      "// a diagram, no notice",
      "// ```",
      "//",
      ...fenced("// "),
      "",
      "export const x = 1;",
    ].join("\n");
    expect(otherLicence(ts)).toBe("MPL-2.0 AND MIT");
    expect(noticeBlock(ts)).toBe(MIT);
    // a stylesheet's, in a block comment
    const css = ["/* SPDX-License-Identifier: MPL-2.0 AND MIT */", "/*", ...fenced(" * "), " */", ".a {}"].join("\n");
    expect(otherLicence(css)).toBe("MPL-2.0 AND MIT");
    expect(noticeBlock(css)).toBe(MIT);
    expect(otherLicence("// SPDX-License-Identifier: MPL-2.0\n")).toBeNull();
    expect(otherLicence("/* SPDX-License-Identifier: MPL-2.0 */\n")).toBeNull();
    // a block that names no copyright, or one left open by code, is none
    expect(noticeBlock("// ```text\n// a diagram\n// ```\nexport {};\n")).toBeNull();
    expect(noticeBlock("// ```text\n// Copyright (c) X\nexport {};\n// ```\n")).toBeNull();
  });

  const scratch = mkdtempSync(join(tmpdir(), "ngfxe-notices-"));
  afterAll(() => {
    rmSync(scratch, { recursive: true, force: true });
  });
  /** A repository of the test's own: a page (`src/site`) and the package its link reaches (`src/kit`), Vite,
   *  Rolldown (its licence and the file it names), and the files given under the packages. */
  const repo = (name: string, files: Record<string, string>): string => {
    const root = join(scratch, name);
    const put = (path: string, text: string) => {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), text);
    };
    put(
      "package-lock.json",
      JSON.stringify({
        packages: {
          "": {},
          "src/site": { dependencies: { "@ngfxe/kit": "0.1.0" } },
          "src/kit": {},
          "node_modules/@ngfxe/kit": { resolved: "src/kit", link: true },
          "node_modules/vite": { version: "8.0.0", license: "MIT", dev: true },
          "node_modules/rolldown": { version: "1.0.0", license: "MIT", dev: true },
        },
      }),
    );
    put("repo-policy.toml", "[notices]\nnpm = [\n]\n");
    put("node_modules/vite/package.json", JSON.stringify({ repository: "https://example.org/vite" }));
    put("node_modules/vite/LICENSE.md", "Vite's licence");
    put("node_modules/rolldown/package.json", JSON.stringify({ repository: "https://example.org/rolldown" }));
    put("node_modules/rolldown/LICENSE", "Rolldown's licence");
    put("node_modules/rolldown/THIRD-PARTY-LICENSE", "the licences of what Rolldown derives from");
    // a file of the package's that no licence names is not read
    put("node_modules/rolldown/README.md", "Rolldown's readme");
    put("src/kit/src/own.ts", "// SPDX-License-Identifier: MPL-2.0\nexport {};\n");
    for (const [path, text] of Object.entries(files)) put(path, text);
    return root;
  };

  it("is listed with its notice, after what the build writes into the page", () => {
    const theirs = ["// SPDX-License-Identifier: MPL-2.0 AND MIT", ...fenced("// "), "export {};"].join("\n");
    const root = repo("listed", {
      "src/kit/src/components/theirs.tsx": theirs,
      // the kit's dependencies' own folders are no part of its code
      "src/kit/src/node_modules/x/index.ts": "// SPDX-License-Identifier: MIT\n",
    });
    expect(otherCode(root, ["src/kit", "src/site"])).toEqual([
      { path: "src/kit/src/components/theirs.tsx", licence: "MPL-2.0 AND MIT", notice: MIT },
    ]);
    const text = renderNotices("A page", ["src/site"], root);
    const under = (words: string) => `\n${words}\n${"-".repeat(words.length)}\n\n`;
    expect(text).toContain(
      under("Written into the page by its build (2)") +
        "- vite 8.0.0 -- MIT <https://example.org/vite>: its module-preload helper, in the page's scripts\n" +
        "  LICENSE.md [N1]\n" +
        "- rolldown 1.0.0 -- MIT <https://example.org/rolldown>: its runtime helpers (CommonJS interop, module " +
        "namespaces), in the page's scripts\n" +
        "  LICENSE [N2], THIRD-PARTY-LICENSE [N3]\n",
    );
    expect(text).toContain(
      under("Code of other projects in ngfxe's own packages (1)") +
        "- src/kit/src/components/theirs.tsx (MPL-2.0 AND MIT): its notice [N4]\n",
    );
    expect(text).toContain(
      `\n[N1]\nVite's licence\n\n[N2]\nRolldown's licence\n\n[N3]\nthe licences of what Rolldown derives from\n\n` +
        `[N4]\n${MIT}\n`,
    );
    expect(text).not.toContain("Rolldown's readme");
  });

  it("fails the build where a file keeps no notice, naming it", () => {
    const root = repo("bare", {
      "src/kit/src/planted.ts":
        "// SPDX-License-Identifier: MPL-2.0 AND BSD-3-Clause\n// No notice here.\nexport {};\n",
    });
    expect(() => renderNotices("A page", ["src/site"], root)).toThrow(
      /src\/kit\/src\/planted\.ts \(MPL-2\.0 AND BSD-3-Clause\): keeps no notice/,
    );
  });

  it("credits shadcn/ui's in the kit: each file that says it is theirs names MIT and keeps their notice", () => {
    const kit = fileURLToPath(new URL("../src/", import.meta.url));
    const theirs: string[] = [];
    const visit = (dir: string): void => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = join(dir, e.name);
        if (e.isDirectory()) visit(p);
        else if (/\.tsx?$/.test(e.name) && /^\/\/ shadcn\/ui's /m.test(readFileSync(p, "utf8").split("\n")[1] ?? ""))
          theirs.push(p);
      }
    };
    visit(kit);
    expect(theirs.length).toBe(19);
    for (const p of theirs) {
      const text = readFileSync(p, "utf8");
      expect(otherLicence(text), p).toBe("MPL-2.0 AND MIT");
      expect(noticeBlock(text), p).toMatch(/^Copyright \(c\) 2023 shadcn\n\nPermission is hereby granted/);
    }
  });
});

describe("the rows of the packages with no licence file", () => {
  it("are read from [notices] npm alone", () => {
    const policy = [
      "[npm]",
      'licenses = ["MIT"]',
      "",
      "[notices]",
      'crates = [{ package = "x", licence = "MIT", copyright = "Copyright (c) X" }]',
      "npm = [",
      '  { package = "y", licence = "MIT", copyright = "Copyright (c) 2025 Y", read = "https://example.org, 2026-11-03" },',
      "]",
      "",
    ].join("\n");
    expect(noticeRows(policy)).toEqual([
      { package: "y", licence: "MIT", copyright: "Copyright (c) 2025 Y", read: "https://example.org, 2026-11-03" },
    ]);
  });
});
