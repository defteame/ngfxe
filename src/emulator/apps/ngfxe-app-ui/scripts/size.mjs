// SPDX-License-Identifier: MPL-2.0
// The production build's size (`npm run size [-- DIR]`, after `npm run build`): each file of `dist/` (or DIR) raw,
// gzip -9 and brotli 11, and the app's own JavaScript (the core's files apart: `coreFiles`) against `BUDGET_BR`.
// `@ngfxe/core`'s client, which the app's chunks carry, counts as the app's. The firmware studio has its own script
// (`src/firmware-tools/apps/ngfxe-fw-studio-ui/scripts/size.mjs`). The budget is a release build's: a development
// build's other themes (`themes/`, `NGFXE_UI_THEMES=all`) are reported apart and not counted. Writes `sizes.json`
// beside the build; exits 1 over the budget, and when a worker of the core's is counted as the app's.
import { brotliCompressSync, constants, gzipSync } from "node:zlib";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";

/** The app's JavaScript, brotli: 250,000 B at first, raised as features need it, each time to the measured size and a
 *  margin, to the next thousand — last for a phone's files over Bluetooth and USB, a Bluetooth headset, the
 *  synchronisation with a computer, and what a page says of files the browser lost: 671,419 B measured, a release's
 *  build, + 5 %. */
const BUDGET_BR = 705_000;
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

/** The core's source files' names (`src/emulator/libs/app/ngfxe-core/src/*.ts`: `worker`, `audio-worklet`, …). */
function coreNames() {
  const dir = join(import.meta.dirname, "..", "..", "..", "libs", "app", "ngfxe-core", "src");
  if (!existsSync(dir)) return new Set();
  return new Set(
    readdirSync(dir)
      .filter((n) => n.endsWith(".ts"))
      .map((n) => n.slice(0, -3)),
  );
}

/** The core's files: the chunks of its sources (the manifest names each chunk's source), the files a chunk emits named
 *  after a core source (its worker and audio worklet, named by their entry file), and the wasm module. */
function coreFiles() {
  const m = join(dist, ".vite", "manifest.json");
  if (!existsSync(m)) return new Set();
  const manifest = JSON.parse(readFileSync(m, "utf8"));
  const names = coreNames();
  const out = new Set();
  for (const [src, chunk] of Object.entries(manifest)) {
    // the core's sources as the manifest names them from the app (`../../libs/app/ngfxe-core/src/…`)
    const ofCore = /(^|\/)(libs\/app\/ngfxe-core|@ngfxe\/core)\//.test(src);
    if (ofCore) out.add(chunk.file);
    for (const a of chunk.assets ?? []) {
      const base = a.slice(a.lastIndexOf("/") + 1).replace(/-[\w-]{8}\.\w+$/, "");
      if (ofCore || names.has(base) || a.endsWith(".wasm")) out.add(a);
    }
  }
  return out;
}

const core = coreFiles();
const coreSources = coreNames();
const rows = [];
for (const p of files(dist)) {
  const name = relative(dist, p).replaceAll("\\", "/");
  const bytes = readFileSync(p);
  const brotli = brotliCompressSync(bytes, {
    params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length },
  }).length;
  const gzip = gzipSync(bytes, { level: 9 }).length;
  // wasm glue is the core's too, the PC module's included: the core's worker loads it on the first content install, and
  // the manifest does not list it
  const glue = /(^|\/)ngfxe_web_[a-z]+-[\w-]{8}\.js$/.test(name);
  // and a worker the core's worker starts (LLE's maker, `worker-maker-lle.ts`), also unlisted
  const worker = /(^|\/)(worker(-[a-z0-9]+)*)-[\w-]{8}\.js$/.exec(name);
  const coreWorker = worker !== null && coreSources.has(worker[2]);
  // the skin packages `cargo xtask web` puts beside the app (`skins/<id>/`)
  const kind = name.startsWith("skins/")
    ? "photo"
    : name.startsWith("themes/")
      ? "theme"
      : core.has(name) || glue || coreWorker || name.endsWith(".wasm")
        ? "core"
        : name.endsWith(".js")
          ? "app-js"
          : name.endsWith(".css")
            ? "app-css"
            : name.endsWith(".html")
              ? "html"
              : "asset";
  rows.push({ file: name, kind, raw: statSync(p).size, gzip9: gzip, brotli11: brotli });
}
rows.sort((a, b) => a.kind.localeCompare(b.kind) || b.brotli11 - a.brotli11);
const sum = (k) => rows.filter((r) => k(r)).reduce((a, r) => a + r.brotli11, 0);
const appJs = sum((r) => r.kind === "app-js");
// the page: what loading it fetches (skin pictures load when a phone shows one, other themes when chosen; both apart)
const total = sum((r) => r.kind !== "photo" && r.kind !== "theme");
const photos = sum((r) => r.kind === "photo");
const themes = sum((r) => r.kind === "theme");
for (const r of rows) {
  console.log(
    `size: ${r.file.padEnd(40)} ${r.kind.padEnd(8)} ${String(r.raw).padStart(9)} ${String(r.gzip9).padStart(9)} ${String(r.brotli11).padStart(9)}`,
  );
}
// a file counted as the app's that is named, its hash apart, after a worker of the core's sources: the count above missed it
const missed = rows.filter((r) => {
  const source = r.file.slice(r.file.lastIndexOf("/") + 1).replace(/-[\w-]{8}\.js$/, "");
  return r.kind === "app-js" && source.includes("worker") && coreSources.has(source);
});
for (const r of missed) console.log(`size: ${r.file}: a worker of the core's, counted as the app's`);
const within = appJs <= BUDGET_BR;
console.log(
  `size: the app's JavaScript ${appJs} B brotli: ${within ? "within" : "OVER"} the ${BUDGET_BR} B budget; ` +
    `its CSS ${sum((r) => r.kind === "app-css")} B; the core's files ${sum((r) => r.kind === "core")} B; the page ${total} B brotli ` +
    `(the skin packages beside it, their pictures fetched when shown: ${photos} B)` +
    (themes > 0 ? `; a development build's other themes beside it, in no budget: ${themes} B` : ""),
);
writeFileSync(
  join(dist, "sizes.json"),
  JSON.stringify(
    {
      budget_app_js_br: BUDGET_BR,
      app_js_br: appJs,
      total_br: total,
      photos_br: photos,
      themes_br: themes,
      files: rows,
    },
    null,
    2,
  ) + "\n",
);
process.exit(within && missed.length === 0 ? 0 : 1);
