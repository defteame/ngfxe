// SPDX-License-Identifier: MPL-2.0
// The two shapes of one build compared (`NGFXE_UI_THEMES`: `default`, a release's; `all`, a development build's). The
// development build must be the release with the other themes beside each page and nothing else:
//
// - every release file in it byte for byte, except each page's `index.html`, which may carry the loader's one tag
//   (`../src/vite.ts`'s `withoutLoader` gives the release's page back exactly);
// - every extra file under a `themes/` folder beside such a page, its loader among them, and no `themes/` folder in the
//   release; each theme's fonts with their licences (`<package>.LICENSE.txt` beside the font files);
// - the app's page may also carry the diagnostics collector (`diag/collector.<hash>.js` and its one tag:
//   `src/emulator/apps/ngfxe-app-ui/build/diag.ts`), which the release never has (no `diag/` file, no page with the
//   tag). That page's service worker (`sw.js`) may then differ in its build description's `version` alone, a digest of
//   the bundle's files: masked in both, every other byte the same.
//
// The size report `cargo xtask web` (its build, then `size`) writes beside the pages, `sizes.json`, is no page's file
// and is left out.
//
// Exit 0 when that holds, 1 with each difference listed.
//
//   node test/shapes.mjs RELEASE_DIR DEVELOPMENT_DIR      (two builds' folders: `cargo xtask web build --themes …`'s
//                                                          `--out`, or one page's `dist/` each)
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

import { withoutLoader } from "../src/vite.ts";

/** The diagnostics collector's tag in a page (the development shape's alone: the app's `build/diag.ts`). */
const COLLECTOR_TAG = /<script type="module" src="\.\/diag\/collector\.[0-9a-f]{10}\.js"><\/script>\n[ \t]*/g;

/** The page without the diagnostics collector's tag, or null where it carries none or more than one. */
function withoutCollector(html) {
  const tags = [...html.matchAll(COLLECTOR_TAG)];
  if (tags.length !== 1) return null;
  return html.slice(0, tags[0].index) + html.slice(tags[0].index + tags[0][0].length);
}

/** A service worker's build description's version: `"version":"<16 hex>"`, JSON in the script's string (its quotes
 *  escaped there, or not). */
const SW_VERSION = /(\\?"version\\?":\\?")([0-9a-f]{16})(\\?")/g;

/** The worker's text with its one version masked, or null where its description holds none or more than one. */
function versionMasked(js) {
  if ([...js.matchAll(SW_VERSION)].length !== 1) return null;
  return js.replace(SW_VERSION, (_, open, version, close) => `${open}${"0".repeat(version.length)}${close}`);
}

const [release, dev] = process.argv.slice(2);
if (release === undefined || dev === undefined) {
  console.error("usage: node test/shapes.mjs RELEASE_DIR DEVELOPMENT_DIR");
  process.exit(2);
}

/** Every file under a folder, by its path from it (`/`-separated). */
function tree(dir) {
  const out = new Map();
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else out.set(relative(dir, p).replaceAll("\\", "/"), p);
    }
  };
  walk(dir);
  return out;
}

/** What a build's folder holds that is no page's file: `cargo xtask web`'s size report. */
const REPORTS = ["sizes.json"];

const a = tree(release);
const b = tree(dev);
for (const r of REPORTS) {
  a.delete(r);
  b.delete(r);
}
const wrong = [];
const themed = new Set();
/** The pages whose service worker differs from the release's in its version alone (the collector's pages). */
const versioned = new Set();
let same = 0;

for (const [name, path] of a) {
  if (/(^|\/)themes\//.test(name)) wrong.push(`${name}: a theme's file in the release's shape`);
  if (/(^|\/)diag\//.test(name)) wrong.push(`${name}: the diagnostics collector in the release's shape`);
  const other = b.get(name);
  if (other === undefined) {
    wrong.push(`${name}: in the release's shape alone`);
    continue;
  }
  const x = readFileSync(path);
  const y = readFileSync(other);
  if (/(^|\/)index\.html$/.test(name) && [...x.toString("utf8").matchAll(COLLECTOR_TAG)].length > 0)
    wrong.push(`${name}: the diagnostics collector's tag in a page of the release's shape`);
  if (x.equals(y)) {
    same += 1;
    continue;
  }
  // a service worker beside a page that carries the collector's one tag: its version alone may differ (the head)
  if (/(^|\/)sw\.js$/.test(name)) {
    const page = b.get(`${name.slice(0, name.length - "sw.js".length)}index.html`);
    const collected = page !== undefined && withoutCollector(readFileSync(page, "utf8")) !== null;
    const mx = versionMasked(x.toString("utf8"));
    const my = versionMasked(y.toString("utf8"));
    if (collected && mx !== null && my !== null && mx === my) {
      versioned.add(name);
      continue;
    }
    const why = !collected
      ? "its page carries no collector's tag, so not even its version may differ"
      : mx === null || my === null
        ? "its build description holds no one version"
        : "beyond its build description's version";
    wrong.push(`${name}: different bytes (${why})`);
    continue;
  }
  const page = y.toString("utf8");
  const lessCollector = withoutCollector(page) ?? page;
  if (/(^|\/)index\.html$/.test(name) && withoutLoader(lessCollector) === x.toString("utf8")) {
    themed.add(name.slice(0, name.length - "index.html".length));
    continue;
  }
  wrong.push(`${name}: different bytes`);
}

const extra = new Map();
for (const name of b.keys()) {
  if (a.has(name)) continue;
  const at = name.search(/(^|\/)(themes|diag)\//);
  const page = at < 0 ? null : name.slice(0, at === 0 ? 0 : at + 1);
  if (page === null || !themed.has(page)) {
    wrong.push(`${name}: in the development shape alone, outside a themed page's themes/`);
    continue;
  }
  extra.set(page, (extra.get(page) ?? 0) + 1);
}

// each themed page's loader is among its files
for (const page of themed) {
  const html = readFileSync(b.get(`${page}index.html`) ?? "", "utf8");
  const loader = /src="\.\/themes\/(loader\.[0-9a-f]{10}\.js)"/.exec(html)?.[1];
  if (loader === undefined || !b.has(`${page}themes/${loader}`))
    wrong.push(`${page}index.html: its loader is not beside it`);
  // a page that carries the diagnostics collector's tag has its file beside it
  const collector = /src="\.\/diag\/(collector\.[0-9a-f]{10}\.js)"/.exec(html)?.[1];
  if (collector !== undefined && !b.has(`${page}diag/${collector}`))
    wrong.push(`${page}index.html: its diagnostics collector is not beside it`);
}

// a theme's fonts and their licences: a folder of font files holds a licence's text too
const fontDirs = new Map();
for (const name of b.keys()) {
  const m = /^(.*themes\/[^/]+\/fonts)\/([^/]+)$/.exec(name);
  if (m === null) continue;
  const d = fontDirs.get(m[1]) ?? { fonts: 0, licences: 0 };
  if (/\.woff2?$/.test(m[2])) d.fonts += 1;
  if (m[2].endsWith(".LICENSE.txt")) d.licences += 1;
  fontDirs.set(m[1], d);
}
for (const [dir, d] of fontDirs)
  if (d.fonts > 0 && d.licences === 0) wrong.push(`${dir}: fonts with no licence beside them`);

for (const w of wrong) console.error(`shapes: ${w}`);
const pages = [...themed].sort().map((p) => `${p === "" ? "./" : p} (${extra.get(p) ?? 0} files)`);
if (wrong.length > 0) {
  console.error(`shapes: ${wrong.length} differences beyond the themes`);
  process.exit(1);
}
if (themed.size === 0) {
  console.error("shapes: no page of the development shape carries the themes' loader");
  process.exit(1);
}
const versions =
  versioned.size === 0 ? "" : `; the version alone of ${[...versioned].sort().join(", ")} (its page's collector)`;
console.log(
  `shapes: ok -- ${same} files byte for byte the same; the themes beside ${pages.join(", ")}${versions}; nothing else differs`,
);
