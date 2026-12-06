// SPDX-License-Identifier: MPL-2.0
// The page's size (`npm run size`, part of `npm run check`): the script and the CSS its entry loads, as the build's
// manifest names them (the entry, its static imports and their CSS), gzipped at level 9 against the budget. The fonts
// load on use and are reported beside it. Without DIST it builds the page into a temporary folder, so a running
// server's `dist/` stays as it is. Exits 1 over the budget, 2 without a build.
//
//   node scripts/size.mjs [DIST]

import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { gzipSync } from "node:zlib";

/** The page's script and CSS, gzip -9: 286,733 B when first measured, + 10 %, to the next thousand. */
export const BUDGET_GZIP = 316_000;

/** The files the page's entry loads (`index.html` in the manifest): its chunk, the chunks it imports, their CSS. */
export function visitOf(manifest, entry = "index.html") {
  const out = new Set();
  const todo = [entry];
  while (todo.length > 0) {
    const chunk = manifest[todo.pop()];
    if (chunk === undefined || out.has(chunk.file)) continue;
    out.add(chunk.file);
    for (const css of chunk.css ?? []) out.add(css);
    todo.push(...(chunk.imports ?? []));
  }
  return [...out].sort();
}

/** The build in `dist` measured: each file of the visit and each font, and the visit's gzip total against `budget`. */
export function measure(dist, budget = BUDGET_GZIP) {
  const path = join(dist, ".vite", "manifest.json");
  if (!existsSync(path)) return null;
  const manifest = JSON.parse(readFileSync(path, "utf8"));
  const sized = (file) => {
    const bytes = readFileSync(join(dist, file));
    return { file, raw: bytes.length, gzip: gzipSync(bytes, { level: 9 }).length };
  };
  const visit = visitOf(manifest).map(sized);
  const fonts = [...new Set(Object.values(manifest).flatMap((c) => c.assets ?? []))]
    .filter((f) => /\.woff2?$/.test(f))
    .sort()
    .map(sized);
  const gzip = visit.reduce((sum, f) => sum + f.gzip, 0);
  return { visit, fonts, gzip, budget, ok: visit.length > 0 && gzip <= budget };
}

if (process.argv[1] !== undefined && import.meta.filename === process.argv[1]) {
  let dist = parseArgs({ allowPositionals: true }).positionals[0];
  let made = null;
  if (dist === undefined) {
    const { build } = await import("vite");
    made = mkdtempSync(join(tmpdir(), "ngfxe-catalog-size-"));
    dist = made;
    await build({
      root: join(import.meta.dirname, ".."),
      logLevel: "warn",
      build: { outDir: dist, emptyOutDir: true },
    });
  }
  const m = measure(dist);
  if (made !== null) rmSync(made, { recursive: true, force: true });
  if (m === null) {
    console.error(`size: no build in ${dist} (vite build writes it)`);
    process.exit(2);
  }
  for (const f of [...m.visit, ...m.fonts]) {
    console.log(`size: ${f.file.padEnd(48)} ${String(f.raw).padStart(9)} B, ${String(f.gzip).padStart(8)} B gzip`);
  }
  console.log(
    `size: the page's script and CSS ${m.gzip} B gzip: ${m.ok ? "within" : "OVER"} its ${m.budget} B budget ` +
      `(the fonts beside it: ${m.fonts.reduce((sum, f) => sum + f.gzip, 0)} B)`,
  );
  process.exitCode = m.ok ? 0 : 1;
}
