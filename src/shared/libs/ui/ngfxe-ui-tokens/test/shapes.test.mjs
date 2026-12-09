// SPDX-License-Identifier: MPL-2.0
// The shapes check (`./shapes.mjs`) over two builds' folders made here, each with a page like the app's: the release's
// (the page, a script, its service worker) and the development shape's (the same page with the loader's and the
// diagnostics collector's tags, both files beside it, and its service worker). A pair as a build makes them passes,
// also when the workers differ in their version alone; a worker that differs beyond it fails, as does a version that
// differs beside a page with no collector tag, and a release with a `diag/` file or the collector's tag; the size report
// `cargo xtask web` writes beside a build is left out.

import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";

const SHAPES = join(dirname(fileURLToPath(import.meta.url)), "shapes.mjs");
const root = mkdtempSync(join(tmpdir(), "ngfxe-shapes-"));
after(() => rmSync(root, { recursive: true, force: true }));

const LOADER = "loader.0123456789.js";
const COLLECTOR = "collector.abcdef0123.js";
/** The release's page; the development shape's carries the loader's tag and the collector's before its own script. */
const PAGE = `<!doctype html>\n<html>\n  <head>\n    <script type="module" src="./assets/main.js"></script>\n  </head>\n</html>\n`;
const DEV_PAGE = PAGE.replace(
  `<script type="module" src="./assets/main.js">`,
  `<script type="module" src="./themes/${LOADER}"></script>\n    ` +
    `<script type="module" src="./diag/${COLLECTOR}"></script>\n    ` +
    `<script type="module" src="./assets/main.js">`,
);
/** A service worker as the app's build writes it: its build description in a string, its quotes escaped. */
const sw = (version, shell = "assets/main.js") =>
  `var e="{\\"version\\":\\"${version}\\",\\"shell\\":[\\"./\\",\\"${shell}\\"],\\"later\\":[]}";self.d=JSON.parse(e);\n`;

let n = 0;
/** Two builds' folders from their files (path → text), the shapes check run over them: its exit and its words. */
function check(release, dev) {
  const at = join(root, String(n++));
  for (const [side, files] of [
    ["release", release],
    ["dev", dev],
  ]) {
    for (const [name, text] of Object.entries(files)) {
      const p = join(at, side, name);
      mkdirSync(dirname(p), { recursive: true });
      writeFileSync(p, text);
    }
  }
  const r = spawnSync(process.execPath, [SHAPES, join(at, "release"), join(at, "dev")], { encoding: "utf8" });
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

/** A pair as a build makes it: the development shape's worker `devVersion`'s. */
function pair(devVersion = "0123456789abcdef") {
  const release = {
    "app/index.html": PAGE,
    "app/assets/main.js": "console.log(1);\n",
    "app/sw.js": sw("0123456789abcdef"),
  };
  const dev = {
    "app/index.html": DEV_PAGE,
    "app/assets/main.js": "console.log(1);\n",
    "app/sw.js": sw(devVersion),
    [`app/themes/${LOADER}`]: "/* the themes */\n",
    [`app/diag/${COLLECTOR}`]: "/* the collector */\n",
  };
  return { release, dev };
}

test("a pair as a build makes it passes", () => {
  const { release, dev } = pair();
  const r = check(release, dev);
  assert.equal(r.code, 0, r.out);
  assert.match(
    r.out,
    /^shapes: ok -- 2 files byte for byte the same; the themes beside app\/ \(2 files\); nothing else differs/,
  );
});

test("workers that differ in their version alone pass, beside the collector's page, and say so", () => {
  const { release, dev } = pair("fedcba9876543210");
  const r = check(release, dev);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /the version alone of app\/sw\.js \(its page's collector\); nothing else differs/);
});

test("a worker that differs beyond its version fails", () => {
  const { release, dev } = pair("fedcba9876543210");
  dev["app/sw.js"] = sw("fedcba9876543210", "assets/other.js");
  const r = check(release, dev);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /shapes: app\/sw\.js: different bytes \(beyond its build description's version\)/);
});

test("a version that differs beside a page with no collector's tag fails", () => {
  const { release, dev } = pair("fedcba9876543210");
  dev["app/index.html"] = DEV_PAGE.replace(`<script type="module" src="./diag/${COLLECTOR}"></script>\n    `, "");
  delete dev[`app/diag/${COLLECTOR}`];
  const r = check(release, dev);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /app\/sw\.js: different bytes \(its page carries no collector's tag/);
});

test("a release with a file under diag/ fails", () => {
  const { release, dev } = pair();
  release[`app/diag/${COLLECTOR}`] = "/* the collector */\n";
  const r = check(release, dev);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /shapes: app\/diag\/collector\.abcdef0123\.js: the diagnostics collector in the release's shape/);
});

test("a release page that carries the collector's tag fails", () => {
  const { release, dev } = pair();
  release["app/index.html"] = DEV_PAGE.replace(`<script type="module" src="./themes/${LOADER}"></script>\n    `, "");
  const r = check(release, dev);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /shapes: app\/index\.html: the diagnostics collector's tag in a page of the release's shape/);
});

test("the size report `cargo xtask web` writes beside a build is no page's file: left out", () => {
  const { release, dev } = pair();
  release["sizes.json"] = "{}\n";
  const r = check(release, dev);
  assert.equal(r.code, 0, r.out);
  // a page's own file of that name is held as any other
  const page = pair();
  page.release["app/sizes.json"] = "{}\n";
  const deeper = check(page.release, page.dev);
  assert.equal(deeper.code, 1, deeper.out);
  assert.match(deeper.out, /shapes: app\/sizes\.json: in the release's shape alone/);
});
