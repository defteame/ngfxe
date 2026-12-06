// SPDX-License-Identifier: MPL-2.0
// A run of shots against its baseline, for the shot scripts that keep none of their own (the catalog browser's
// `test/shots.mjs`, the firmware studio's `test/studio-shots.mjs`, the landing site's `test/site-shots.mjs`): each
// picture of the run against the baseline's of its name, compared as the shot matrix compares (`./png-diff.mjs`: a
// pixel moved past the threshold and no anti-aliased edge's), a report page of the changes side by side (baseline, run,
// the moves), `report.json`, and with `--accept` the run kept as the baseline. Exit 1 where any picture differs, is new
// or is missing.
//
//   node tools/browser/shot-diff.mjs --baseline DIR --run DIR [--out DIR] [--threshold T] [--pixels N]
//        [--mask-bottom N] [--accept]
//
// - `--out`: where the report goes (the run's folder by default); its `diff/` holds the pictures of the moves.
// - `--threshold`: a pixel's colour move allowed (YIQ, 0.1 by default, as the matrix's); `--pixels`: the pixels a
//   picture may have moved past it and still be the same (16, as the matrix's).
// - `--mask-bottom`: the last N rows of every picture left out of the comparison: a foot that held what changes run to
//   run (the catalog's status bar, its folder and time, in a run before they were fixed).

import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { differsBelow, pixelDiff } from "./png-diff.mjs";
import { pngEncode, pngPixels } from "./png.mjs";

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

/** The pictures a folder holds, by name (no extension). */
const pictures = (dir) =>
  existsSync(dir)
    ? readdirSync(dir)
        .filter((f) => f.endsWith(".png"))
        .map((f) => f.slice(0, -4))
        .sort()
    : [];

/** The run's pictures against the baseline's: each `{ name, status, pixels, aa, differsBelow }`, `status` one of
 *  `same`, `differs`, `new` (no baseline of it) or `missing` (the baseline's, not in the run); the moves' pictures
 *  written to `out`'s `diff/`. `maskBottom`: the rows at each picture's foot left out. */
export function compareRuns({ baseline, run, out = run, threshold = 0.1, pixels = 16, maskBottom = 0 }) {
  const results = [];
  const inRun = pictures(run);
  for (const name of inRun) {
    const bp = join(baseline, `${name}.png`);
    if (!existsSync(bp)) {
      results.push({ name, status: "new" });
      continue;
    }
    const a = pngPixels(readFileSync(bp));
    const c = pngPixels(readFileSync(join(run, `${name}.png`)));
    if (a.w !== c.w || a.h !== c.h) {
      results.push({ name, status: "differs", pixels: a.w * a.h, why: `${a.w}×${a.h} → ${c.w}×${c.h}` });
      continue;
    }
    const d = pixelDiff(a, c, { threshold, masked: (x, y) => y >= a.h - maskBottom });
    if (d.n + d.aa > 0) {
      mkdirSync(join(out, "diff"), { recursive: true });
      writeFileSync(join(out, "diff", `${name}.png`), pngEncode(a.w, a.h, d.out));
    }
    results.push({
      name,
      status: d.n > pixels ? "differs" : "same",
      pixels: d.n,
      aa: d.aa,
      differsBelow: differsBelow(d.moves, pixels),
    });
  }
  for (const name of pictures(baseline)) if (!inRun.includes(name)) results.push({ name, status: "missing" });
  return results;
}

/** The report: `report.html` (what changed, side by side) and `report.json`, in `out`. */
export function writeReport({ baseline, run, out = run, results, threshold = 0.1, pixels = 16, maskBottom = 0 }) {
  mkdirSync(out, { recursive: true });
  const rel = (p) => relative(out, p).replaceAll("\\", "/");
  const changed = results.filter((r) => r.status !== "same");
  const rows = changed
    .map((r) => {
      const b = r.status === "new" ? "" : `<img src="${esc(rel(join(baseline, `${r.name}.png`)))}">`;
      const c = r.status === "missing" ? "" : `<img src="${esc(rel(join(run, `${r.name}.png`)))}">`;
      const dpath = join(out, "diff", `${r.name}.png`);
      const d = existsSync(dpath) ? `<img src="${esc(rel(dpath))}">` : "";
      const said = r.why ?? (r.pixels !== undefined ? `${r.pixels} px` : "");
      return `<h3 class="${r.status}">${esc(r.name)}: ${esc(r.status)} ${esc(said)}</h3><div class="row"><div>${b}</div><div>${c}</div><div>${d}</div></div>`;
    })
    .join("");
  const count = (s) => results.filter((r) => r.status === s).length;
  writeFileSync(
    join(out, "report.html"),
    `<!doctype html><meta charset="utf-8"><title>Shots against their baseline</title><style>body{font:13px system-ui,sans-serif;margin:16px;background:#111;color:#ddd}.row{display:grid;grid-template-columns:repeat(3,1fr);gap:8px;margin:8px 0 24px}img{max-width:100%;border:1px solid #444}.differs{color:#f66}.new,.missing{color:#fc6}</style><h1>${results.length} shots: ${count("same")} the same, ${count("differs")} differ, ${count("new")} new, ${count("missing")} missing</h1><p>${esc(run)} against ${esc(baseline)}; threshold ${threshold}, ${pixels} px allowed${maskBottom > 0 ? `, each picture's last ${maskBottom} rows left out` : ""}. Columns: baseline, this run, the moves (red: the drawing changed; yellow: an edge, not counted).</p>${rows}`,
  );
  writeFileSync(
    join(out, "report.json"),
    JSON.stringify({ baseline, run, threshold, pixels, maskBottom, results }, null, 2) + "\n",
  );
}

/** The run's pictures (and what is said beside each) copied into the baseline. */
export function accept({ baseline, run }) {
  mkdirSync(baseline, { recursive: true });
  for (const f of readdirSync(run))
    if (/\.(png|json)$/.test(f) && f !== "report.json") copyFileSync(join(run, f), join(baseline, f));
}

// run as a script (not imported)
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const opt = (name, dflt) => {
    const i = args.indexOf(name);
    return i >= 0 ? args[i + 1] : dflt;
  };
  const baseline = opt("--baseline");
  const run = opt("--run");
  if (!baseline || !run) {
    console.error(
      "usage: node tools/browser/shot-diff.mjs --baseline DIR --run DIR [--out DIR] [--threshold T] [--pixels N] [--mask-bottom N] [--accept]",
    );
    process.exit(2);
  }
  const out = opt("--out", run);
  const threshold = Number(opt("--threshold", "0.1"));
  const pixels = Number(opt("--pixels", "16"));
  const maskBottom = Number(opt("--mask-bottom", "0"));
  const results = compareRuns({ baseline, run, out, threshold, pixels, maskBottom });
  writeReport({ baseline, run, out, results, threshold, pixels, maskBottom });
  if (args.includes("--accept")) accept({ baseline, run });
  const changed = results.filter((r) => r.status !== "same");
  console.log(
    `shot-diff: ${results.length} shots, ${changed.length} changed (${changed
      .slice(0, 8)
      .map((r) => `${r.name} ${r.status}`)
      .join("; ")}${changed.length > 8 ? "; …" : ""}); ${join(out, "report.html")}`,
  );
  process.exit(changed.length > 0 ? 1 : 0);
}
