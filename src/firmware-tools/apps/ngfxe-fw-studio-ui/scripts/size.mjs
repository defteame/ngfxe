// SPDX-License-Identifier: MPL-2.0
// The firmware studio's build size (`npm run size [-- DIR]`, after `npm run build`): each file of `dist/` (or DIR) raw,
// gzip -9 and brotli 11, and the page's visit (the files its entry imports, their CSS and assets, and every file those
// name, but not chunks loaded on demand), its JavaScript and its total (fonts excluded) each held to a budget this
// script never raises. A development build's extra themes (`NGFXE_UI_THEMES=all`) are reported apart. Writes
// `sizes.json` beside the build; exits 1 over a budget.
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";

/** The page's JavaScript (its chunks and the workers' scripts): 0.5.0's build's 194,333 B brotli + 10 %, rounded up to
 *  a thousand. 0.3.1's was 176,341 B, with the kit's menu, a bottom sheet at a phone's width; the first build's
 *  135,011 B. */
const JS_BUDGET_BR = 214_000;
/** A visit's JavaScript, CSS and both WebAssembly modules, fonts excluded: 0.5.0's build's 1,062,407 B brotli + 10 %,
 *  rounded up to a thousand. 0.4.0's was 959,796 B, its engine the first to read a phone's files and records; 0.3.1's
 *  804,127 B, the first build's 731,204 B. */
const VISIT_BUDGET_BR = 1_169_000;
const dist = process.argv[2] ?? join(import.meta.dirname, "..", "dist");
if (!existsSync(join(dist, "index.html"))) {
  console.error("size: no build in dist/ (npm run build)");
  process.exit(2);
}

function* files(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (e.name !== ".vite") yield* files(p);
    } else if (e.name !== "sizes.json") yield p;
  }
}

/** The page's visit: from its entry in the manifest, the chunks it imports statically, their CSS and assets, then
 *  every file a script or sheet of the visit names. */
function visitOf(entry) {
  const m = join(dist, ".vite", "manifest.json");
  if (!existsSync(m)) return new Set();
  const manifest = JSON.parse(readFileSync(m, "utf8"));
  if (!manifest[entry]) return new Set();
  const onDemand = new Set();
  for (const c of Object.values(manifest)) {
    for (const d of c.dynamicImports ?? []) if (manifest[d]) onDemand.add(manifest[d].file);
  }
  const out = new Set();
  const todo = [entry];
  while (todo.length > 0) {
    const k = todo.pop();
    const c = manifest[k];
    if (!c || out.has(c.file)) continue;
    out.add(c.file);
    for (const f of [...(c.css ?? []), ...(c.assets ?? [])]) out.add(f);
    todo.push(...(c.imports ?? []));
  }
  const all = [...files(dist)]
    .map((p) => relative(dist, p).replaceAll("\\", "/"))
    .filter((f) => !f.startsWith("themes/"));
  const base = (f) => f.slice(f.lastIndexOf("/") + 1);
  const seen = new Set();
  for (let grew = true; grew;) {
    grew = false;
    for (const f of [...out]) {
      if (seen.has(f) || !/\.(js|css)$/.test(f)) continue;
      seen.add(f);
      const text = readFileSync(join(dist, f), "utf8");
      for (const g of all) {
        if (out.has(g) || onDemand.has(g) || g.endsWith(".html") || g.startsWith(".vite/")) continue;
        if (text.includes(base(g))) {
          out.add(g);
          grew = true;
        }
      }
    }
  }
  return out;
}

const visit = visitOf("index.html");
const rows = [];
for (const p of files(dist)) {
  const name = relative(dist, p).replaceAll("\\", "/");
  const bytes = readFileSync(p);
  const brotli = brotliCompressSync(bytes, {
    params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length },
  }).length;
  const gzip = gzipSync(bytes, { level: 9 }).length;
  const kind = name.startsWith("themes/")
    ? "theme"
    : !visit.has(name)
      ? "apart"
      : name.endsWith(".wasm")
        ? "wasm"
        : name.endsWith(".js")
          ? "js"
          : name.endsWith(".css")
            ? "css"
            : /\.woff2?$/.test(name)
              ? "font"
              : "asset";
  rows.push({ file: name, kind, raw: statSync(p).size, gzip9: gzip, brotli11: brotli });
}
rows.sort((a, b) => a.kind.localeCompare(b.kind) || b.brotli11 - a.brotli11);
const sum = (k) => rows.filter((r) => r.kind === k).reduce((a, r) => a + r.brotli11, 0);
for (const r of rows) {
  console.log(
    `size: ${r.file.padEnd(40)} ${r.kind.padEnd(8)} ${String(r.raw).padStart(9)} ${String(r.gzip9).padStart(9)} ${String(r.brotli11).padStart(9)}`,
  );
}
const js = sum("js");
const total = js + sum("css") + sum("wasm");
const ok = visit.size > 0 && js <= JS_BUDGET_BR && total <= VISIT_BUDGET_BR;
console.log(
  `size: the studio's page: its JavaScript ${js} B brotli: ${js <= JS_BUDGET_BR ? "within" : "OVER"} its ${JS_BUDGET_BR} B budget; ` +
    `a visit ${total} B brotli (JavaScript, CSS ${sum("css")} B, WebAssembly ${sum("wasm")} B): ` +
    `${total <= VISIT_BUDGET_BR ? "within" : "OVER"} its ${VISIT_BUDGET_BR} B budget ` +
    `(its fonts beside: ${sum("font")} B; on demand, apart: ${sum("apart")} B)` +
    (sum("theme") > 0 ? `; a development build's other themes beside it, in no budget: ${sum("theme")} B` : ""),
);
writeFileSync(
  join(dist, "sizes.json"),
  JSON.stringify(
    {
      budget_js_br: JS_BUDGET_BR,
      budget_visit_br: VISIT_BUDGET_BR,
      js_br: js,
      css_br: sum("css"),
      wasm_br: sum("wasm"),
      fonts_br: sum("font"),
      visit_br: total,
      themes_br: sum("theme"),
      files: rows,
    },
    null,
    2,
  ) + "\n",
);
process.exit(ok ? 0 : 1);
