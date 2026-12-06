// SPDX-License-Identifier: MPL-2.0
// The UIs' layers, checked from a UI's sources' imports:
//
// - Layers, top to bottom: `app/` (the entry's composition, and any file directly under `src/`), `features/`,
//   `store/`, `model/`, `core/`, `shared/`. A file imports its own layer and those below. Beside them: `styles/`
//   (anyone's), `test/` (the unit tests' setup), and separate entries: the emulator's `pass/` (the access link page:
//   `core/` and `shared/`), `sw/` (the service worker: `model/` alone) and `diag/` (a development build's
//   diagnostics: nothing of the app's).
// - A feature reaches another only through its `index.ts`; what two share and neither owns goes down a layer.
// - A value of `@ngfxe/core` is taken only in `app/`, `core/`, `model/` and `store/` (and the emulator's `diag/`,
//   which reads the core's event wire); a type anywhere.
// - No import cycle between modules (runtime imports; type imports are erased).
// - No React in `model/`.
// - One exported component per file in `app/`, `features/` and `shared/` (an exported function or `memo`/`forwardRef`
//   const with a capitalised, not all-capitals name).
//
// And over the web workspace's packages (`checkPackages`): no package imports an app; the apps (the emulator's, the
// firmware studio's, the site) never import each other; the kit's tiers (base, components, brand, gallery) import
// only their own and those below; and no ngfxe content in the kit (the caller's exceptions, each with its reason).
//
// Unit tests (`*.test.*`, `src/test/`) are held only to the cycle rule. An exception is a row of the caller's list,
// with its reason; one that no import needs any more is a problem itself, so the list only shrinks.

import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, normalize, relative, sep } from "node:path";

const ORDER = ["app", "features", "store", "model", "core", "shared"];
/** The folders beside the layers: what each may import (null: anything). */
const SIDE = { styles: [], test: null, pass: ["core", "shared"], sw: ["model"], diag: [] };
/** Where a value of `@ngfxe/core` may be taken. */
const BOUNDARY = ["app", "core", "model", "store", "diag"];
const SPEC =
  /(?:import|export)\s+(?:type\s+)?(?:[\w*{}\s,]+?\s+from\s+)?["']([^"']+)["']|import\(\s*["']([^"']+)["']\s*\)/g;
const TYPE_ONLY = /^\s*(?:import|export)\s+type\b/;
const COMPONENT =
  /^export\s+(?:function\s+([A-Z][a-z]\w*)\s*[(<]|const\s+([A-Z][a-z]\w*)\s*=\s*(?:memo|forwardRef)\b)/gm;

function walk(d, out = []) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(ts|tsx)$/.test(f) && !f.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/**
 * The problems of the UI whose package is at `root` (its sources in `root/src`), each `[kind, file, what]`, with the
 * files read. `exceptions`: `{ from, to, why }` rows (paths relative to `src/`), each an import the rules allow there.
 */
export function checkLayers(root, exceptions = []) {
  const src = join(root, "src");
  const files = walk(src);
  const rel = (p) => relative(src, p).split(sep).join("/");
  const layerOf = (r) => (r.includes("/") ? r.split("/")[0] : "app");
  const isTest = (r) => /\.test\.tsx?$/.test(r) || r.startsWith("test/");
  const featureOf = (r) => (r.startsWith("features/") ? r.split("/")[1] : null);
  const resolve = (from, spec) => {
    const base = normalize(join(dirname(from), spec.split("?")[0]));
    for (const e of ["", ".ts", ".tsx", "/index.ts", "/index.tsx"]) {
      if (existsSync(base + e) && statSync(base + e).isFile()) return base + e;
    }
    return null;
  };
  const used = new Set();
  const excepted = (r, tr) => {
    const k = exceptions.findIndex((x) => x.from === r && x.to === tr);
    if (k >= 0) used.add(k);
    return k >= 0;
  };
  const problems = [];
  const graph = new Map();
  for (const f of files) {
    const r = rel(f);
    const text = readFileSync(f, "utf8");
    const from = layerOf(r);
    const test = isTest(r);
    const edges = [];
    if (!test && from === "model" && (r.endsWith(".tsx") || /from\s+["']react["']/.test(text)))
      problems.push(["react", r, "model/ is the app's own logic: no React"]);
    if (!test && r.endsWith(".tsx") && ["app", "features", "shared"].includes(from)) {
      const names = [...text.matchAll(COMPONENT)].map((m) => m[1] ?? m[2]);
      if (names.length > 1)
        problems.push(["components", r, `${names.length} components exported: ${names.join(", ")}`]);
    }
    for (const m of text.matchAll(SPEC)) {
      const spec = m[1] ?? m[2];
      const typeOnly = TYPE_ONLY.test(m[0]);
      if (spec.startsWith("@ngfxe/core")) {
        if (!test && !typeOnly && !BOUNDARY.includes(from))
          problems.push(["boundary", r, `${spec}: ${from}/ takes the core's values through core/`]);
        continue;
      }
      if (!spec.startsWith(".")) continue;
      const t = resolve(f, spec);
      if (t === null || !t.startsWith(src)) continue;
      const tr = rel(t);
      if (!typeOnly) edges.push(tr);
      if (test) continue;
      const to = layerOf(tr);
      if (to === "styles" || (from === to && from !== "features")) continue;
      if (excepted(r, tr)) continue;
      if (from === "features" && to === "features") {
        const a = featureOf(r);
        const b = featureOf(tr);
        if (a !== b && !/\/index\.tsx?$/.test(tr))
          problems.push(["feature", r, `${spec}: features/${a} reaches into features/${b}, not through its index.ts`]);
        continue;
      }
      if (from in SIDE) {
        const ok = SIDE[from];
        if (ok !== null && !ok.includes(to)) problems.push(["layer", r, `${spec}: ${from}/ may not import ${to}/`]);
        continue;
      }
      const i = ORDER.indexOf(from);
      const j = ORDER.indexOf(to);
      if (j === -1 || j < i) problems.push(["layer", r, `${spec}: ${from}/ may not import ${to}/, a layer above it`]);
    }
    graph.set(r, edges);
  }
  exceptions.forEach((x, k) => {
    if (!used.has(k)) problems.push(["exception", x.from, `the exception for ${x.to} is no longer needed: remove it`]);
  });
  // cycles: Tarjan's strongly connected components over the modules' runtime imports
  let index = 0;
  const idx = new Map();
  const low = new Map();
  const stack = [];
  const on = new Set();
  const strong = (v) => {
    idx.set(v, index);
    low.set(v, index++);
    stack.push(v);
    on.add(v);
    for (const w of graph.get(v) ?? []) {
      if (isTest(w)) continue;
      if (!idx.has(w)) {
        strong(w);
        low.set(v, Math.min(low.get(v), low.get(w)));
      } else if (on.has(w)) low.set(v, Math.min(low.get(v), idx.get(w)));
    }
    if (low.get(v) === idx.get(v)) {
      const c = [];
      let w;
      do {
        w = stack.pop();
        on.delete(w);
        c.push(w);
      } while (w !== v);
      if (c.length > 1) problems.push(["cycle", c.sort()[0], `a cycle of ${c.length} modules: ${c.join(", ")}`]);
    }
  };
  for (const v of graph.keys()) if (!isTest(v) && !idx.has(v)) strong(v);
  return { files: files.length, problems };
}

// — the packages: the kit's tiers, no package importing an app, the apps apart, no product in the kit —

/** The kit's tiers, bottom to top (`docs/architecture/ui.md#the-layers`): a module imports its own tier and those
 *  below. The base (helpers, the layout and theme modules, the registries' core), the components (primitives,
 *  components, patterns), the gallery; `@ngfxe/brand` stands above the kit. */
const KIT_TIERS = [
  ["base", /^[^/]+\.ts$/],
  ["components", /^components\//],
  ["gallery", /^gallery\//],
];

/** ngfxe's own content (its words, links, name), which belongs in `@ngfxe/brand` or an app, never the kit (a kit
 *  module by one of these names is a problem unless the caller excepts it). */
const PRODUCT = ["privacy.ts", "project.ts", "wordmark.tsx", "update.tsx", "ThemeMenuItems.tsx"];

function sources(dir, out = [], match = /\.(ts|tsx|mjs|js)$/) {
  if (!existsSync(dir)) return out;
  for (const f of readdirSync(dir)) {
    if (f === "node_modules" || f === "dist" || f.startsWith(".")) continue;
    const p = join(dir, f);
    if (statSync(p).isDirectory()) sources(p, out, match);
    else if (match.test(f) && !f.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/**
 * The packages' rules over the web workspace at `web` (its `package.json`'s workspaces), each problem
 * `[kind, file, what]`: `app` (a package imports an app's), `apart` (an app imports another app's), `tier` (the kit's
 * tiers, above), `product` (a kit module with ngfxe's content, unless a `productExceptions` row `{ file, why }` allows
 * it; an unneeded row is a problem itself).
 */
export function checkPackages(web, productExceptions = []) {
  const problems = [];
  const pkgs = JSON.parse(readFileSync(join(web, "package.json"), "utf8")).workspaces.map((d) => {
    const dir = normalize(join(web, d));
    const name = JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).name;
    return { dir, name, app: /(?:^|\/)apps\//.test(d) };
  });
  const packageOf = (p) => pkgs.find((k) => p === k.dir || p.startsWith(k.dir + sep));
  // a package with classes of its own (its `styles.css`, naming its sources to Tailwind): an app that imports it must
  // import that sheet too, or the classes only that package uses are never generated
  const styled = (x) =>
    Object.hasOwn(JSON.parse(readFileSync(join(x.dir, "package.json"), "utf8")).exports ?? {}, "./styles.css");
  const sheets = (dir) =>
    sources(join(dir, "src"), [], /\.css$/)
      .map((f) => readFileSync(f, "utf8"))
      .join("\n");
  for (const k of pkgs) {
    const needs = new Map();
    for (const f of sources(k.dir)) {
      const r = relative(web, f).split(sep).join("/");
      const text = readFileSync(f, "utf8")
        .replace(/\/\*[\s\S]*?\*\//g, "")
        .replace(/(^|[^:"'`])\/\/.*$/gm, "$1");
      for (const m of text.matchAll(SPEC)) {
        const spec = m[1] ?? m[2];
        const to = spec.startsWith(".")
          ? (packageOf(normalize(join(dirname(f), spec))) ?? null)
          : (pkgs.find((x) => spec === x.name || spec.startsWith(`${x.name}/`)) ?? null);
        if (k.app && to !== null && to !== k && !to.app && !/\.test\.tsx?$/.test(f) && styled(to) && !needs.has(to))
          needs.set(to, r);
        if (to === null || to === k || !to.app) continue;
        if (k.app)
          problems.push(["apart", r, `${spec}: ${k.name} imports ${to.name}: the apps never import each other`]);
        else problems.push(["app", r, `${spec}: ${k.name} imports the app ${to.name}`]);
      }
    }
    const css = needs.size > 0 ? sheets(k.dir) : "";
    for (const [to, r] of needs)
      if (!css.includes(`@import "${to.name}/styles.css"`))
        problems.push(["sheet", r, `${k.name} uses ${to.name} but its sheet imports no "${to.name}/styles.css"`]);
  }
  // the kit's tiers and its product modules
  const kit = pkgs.find((k) => k.name === "@ngfxe/ui-kit");
  if (kit) {
    const src = join(kit.dir, "src");
    const tierOf = (rr) => KIT_TIERS.findIndex(([, re]) => re.test(rr));
    for (const f of sources(src)) {
      const rr = relative(src, f).split(sep).join("/");
      if (/\.test\.tsx?$/.test(rr)) continue;
      const from = tierOf(rr);
      const text = readFileSync(f, "utf8");
      for (const m of text.matchAll(SPEC)) {
        const spec = m[1] ?? m[2];
        if (!spec.startsWith(".")) continue;
        const t = relative(src, normalize(join(dirname(f), spec)))
          .split(sep)
          .join("/");
        const to = KIT_TIERS.findIndex(([, re]) => re.test(t) || re.test(`${t}.ts`) || re.test(`${t}.tsx`));
        if (from >= 0 && to > from)
          problems.push([
            "tier",
            `kit/${rr}`,
            `${spec}: the ${KIT_TIERS[from][0]} imports the ${KIT_TIERS[to][0]}, a tier above it`,
          ]);
      }
    }
    const used = new Set();
    for (const p of PRODUCT) {
      if (!existsSync(join(src, p))) continue;
      const k = productExceptions.findIndex((x) => x.file === p);
      if (k >= 0) used.add(k);
      else problems.push(["product", `kit/${p}`, "ngfxe's own content in the kit: it belongs to a package of ngfxe's"]);
    }
    productExceptions.forEach((x, k) => {
      if (!used.has(k)) problems.push(["exception", `kit/${x.file}`, "the exception is no longer needed: remove it"]);
    });
  }
  return { packages: pkgs.length, problems };
}
