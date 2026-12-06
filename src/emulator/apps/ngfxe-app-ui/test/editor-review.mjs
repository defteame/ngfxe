// SPDX-License-Identifier: MPL-2.0
// The visual review of the skin editor's shots: the shot matrix's editor states (`./matrix.mjs`, a run's `shots/` or a
// baseline's folder) and the editor scenes' screens (`./skin-editor-scenes.mjs`, `--shots`), each looked at by a person
// against `CHECKLIST`, not only diffed. This script lays them out and keeps what was found:
//
//   node test/editor-review.mjs --dir DIR [--dir DIR…] [--out DIR] [--check]
//
// - `review.html` (in `--out`, else the first `--dir`): each shot at its size with the detectors' findings boxed on it,
//   the checklist, and the review so far.
// - `review.json`: each shot `{ verdict, findings }`. `verdict` is null until the shot is reviewed, then `"pass"` or
//   `"findings"`; each finding is `{ item, box, words }` (the checklist item, a box in the shot's CSS pixels, a line on
//   what is wrong). A reviewed shot keeps its verdict across runs; a new shot comes in unreviewed.
// - `--check`: exit 1 while any editor shot is unreviewed or has a review finding or a blocking detector finding.

import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, join, relative } from "node:path";

/** The review's checklist, by item. */
export const CHECKLIST = {
  1: "Every mark visible on the dark pictures (nhl-4jx green, rm-37 blue), on the light ones (rh-20 pink), and on the three grounds",
  2: "Nothing clipped: marks at the canvas's edge, the hint line, the tool chip, the top row, the Properties fields",
  3: "Nothing overlapping: marks and panels, a radius dot and its corner's mark, guides' labels and marks",
  4: "Alignment: each mark centred on its point; the rubber band and the guides meeting their points",
  5: "Contrast: casings drawn; selected and unselected marks told apart by their fill",
  6: "Words fit: the hint in two lines; every label whole, no ellipsis on a short word",
  7: "Colours by role: blue points, orange handles and radius dots, teal mirror, magenta guides, red findings",
};

/** The detectors' rules (the page's and the editor's) whose findings on an editor shot fail `--check`. */
export const BLOCKING = new Set([
  "clip",
  "truncated",
  "edge",
  "z",
  "surface",
  "bar",
  "mark-contrast",
  "mark-overlap",
  "hint-line",
]);

/** Whether a shot's record (its `.json`) is of the editor: a matrix state of it, or a scene's screen. */
export const isEditorShot = (meta) =>
  typeof meta?.scene === "string" ||
  (typeof meta?.state === "string" && (meta.state.startsWith("skin-editor") || meta.state.startsWith("skin-poses")));

/** The editor's shots under `dir` (recursively), each `{ name, png, meta }`; `name` is the path under `dir` without
 *  `.png`. */
export function editorShots(dir) {
  const out = [];
  const walk = (d) => {
    for (const n of readdirSync(d)) {
      const f = join(d, n);
      if (statSync(f).isDirectory()) walk(f);
      else if (n.endsWith(".png") && existsSync(`${f.slice(0, -4)}.json`)) {
        const meta = JSON.parse(readFileSync(`${f.slice(0, -4)}.json`, "utf8"));
        if (isEditorShot(meta)) out.push({ name: relative(dir, f).replaceAll("\\", "/").slice(0, -4), png: f, meta });
      }
    }
  };
  walk(dir);
  return out.sort((a, b) => a.name.localeCompare(b.name));
}

/** The kept review (`review.json`) merged with the shots found: every shot once, a known shot's verdict and findings
 *  kept, a new one unreviewed. */
export function merged(kept, shots) {
  const out = { checklist: CHECKLIST, shots: {} };
  for (const s of shots) out.shots[s.name] = kept?.shots?.[s.name] ?? { verdict: null, findings: [] };
  return out;
}

/** What fails `--check`: each unreviewed shot, each review finding, each blocking detector finding. */
export function blockers(review, shots) {
  const out = [];
  for (const s of shots) {
    const r = review.shots[s.name];
    if (r === undefined || r.verdict === null) out.push(`${s.name}: not looked at`);
    else for (const f of r.findings ?? []) out.push(`${s.name}: item ${String(f.item)}: ${f.words}`);
    for (const f of [...(s.meta.checks ?? []), ...(s.meta.findings ?? [])])
      if (BLOCKING.has(f.rule)) out.push(`${s.name}: ${f.rule}: ${f.el}: ${f.detail}`);
  }
  return out;
}

const esc = (t) => String(t).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

/** The review's page: each shot with its boxes drawn, the checklist and what was found. */
function page(review, shots, out) {
  const box = ([x, y, w, h], cls, title, dpr) =>
    `<div class="${cls}" title="${esc(title)}" style="left:${x * dpr}px;top:${y * dpr}px;width:${Math.max(w * dpr, 3)}px;height:${Math.max(h * dpr, 3)}px"></div>`;
  const items = Object.entries(CHECKLIST)
    .map(([n, t]) => `<li value="${n}">${esc(t)}</li>`)
    .join("");
  const cards = shots
    .map((s) => {
      const r = review.shots[s.name];
      const dpr = s.meta.dpr ?? 1;
      const found = [...(s.meta.checks ?? []), ...(s.meta.findings ?? [])];
      const boxes = [
        ...found
          .filter((f) => Array.isArray(f.box) && f.box.length === 4)
          .map((f) => box(f.box, BLOCKING.has(f.rule) ? "det" : "note", `${f.rule}: ${f.el}: ${f.detail}`, dpr)),
        ...(r.findings ?? [])
          .filter((f) => Array.isArray(f.box))
          .map((f) => box(f.box, "rev", `item ${String(f.item)}: ${f.words}`, dpr)),
      ].join("");
      const src = relative(out, s.png).replaceAll("\\", "/");
      const verdict =
        r.verdict === null
          ? `<b class="open">not looked at</b>`
          : r.verdict === "pass"
            ? `<b class="pass">pass</b>`
            : `<b class="fail">findings</b>`;
      return `<section id="${esc(s.name)}"><h2>${esc(s.name)} ${verdict}</h2><div class="row"><div class="shot"><img src="${esc(src)}" loading="lazy">${boxes}</div><div class="side"><ol>${items}</ol>${
        found.length
          ? `<h3>Detectors</h3><ul>${found.map((f) => `<li class="${BLOCKING.has(f.rule) ? "det" : ""}">${esc(f.rule)}: ${esc(f.el)}: ${esc(f.detail)}</li>`).join("")}</ul>`
          : ""
      }${(r.findings ?? []).length ? `<h3>Review</h3><ul>${r.findings.map((f) => `<li>item ${String(f.item)}: ${esc(f.words)}</li>`).join("")}</ul>` : ""}</div></div></section>`;
    })
    .join("");
  const looked = shots.filter((s) => review.shots[s.name].verdict !== null).length;
  return `<!doctype html><meta charset="utf-8"><title>The editor's visual review</title><style>
body{font:14px system-ui,sans-serif;margin:16px;background:#f6f6f6;color:#111}
section{background:#fff;border:1px solid #ccc;margin:0 0 16px;padding:8px}
.row{display:flex;gap:12px;align-items:flex-start;flex-wrap:wrap}.shot{position:relative;overflow:auto;max-width:100%}
.shot img{display:block}.shot div{position:absolute;box-sizing:border-box;pointer-events:auto}
.det{border:2px solid #d00}.rev{border:2px dashed #a0a}.note{border:1px dotted #888}
.side{max-width:520px}.pass{color:#070}.fail{color:#c00}.open{color:#a60}li.det{color:#c00;border:0}
</style><h1>The editor's visual review: ${String(looked)} of ${String(shots.length)} shots looked at</h1>${cards}`;
}

// ---- the command ----

if (import.meta.filename === process.argv[1]) {
  const args = process.argv.slice(2);
  const dirs = args.flatMap((a, i) => (args[i - 1] === "--dir" ? [a] : []));
  const outAt = args.indexOf("--out");
  const out = outAt >= 0 ? args[outAt + 1] : dirs[0];
  if (dirs.length === 0 || out === undefined) {
    console.error("usage: node test/editor-review.mjs --dir DIR [--dir DIR…] [--out DIR] [--check]");
    process.exit(2);
  }
  // each folder's shots under its own name when several are given (`baseline/…`, `scenes/dark/…`), with its index in
  // the list where two folders share a name
  const label = (d, i) => {
    const own = basename(d);
    return dirs.filter((x) => basename(x) === own).length > 1 ? `${own}-${String(i + 1)}` : own;
  };
  const shots = dirs.flatMap((d, i) =>
    editorShots(d).map((s) => ({ ...s, name: dirs.length > 1 ? `${label(d, i)}/${s.name}` : s.name })),
  );
  const file = join(out, "review.json");
  const review = merged(existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : null, shots);
  writeFileSync(file, `${JSON.stringify(review, null, 1)}\n`);
  writeFileSync(join(out, "review.html"), page(review, shots, out));
  const block = blockers(review, shots);
  console.log(
    `editor review: ${String(shots.length)} shots; ${String(block.length)} blocking; ${join(out, "review.html")}`,
  );
  if (args.includes("--check")) {
    for (const b of block.slice(0, 200)) console.log(`  ${b}`);
    process.exit(block.length === 0 ? 0 : 1);
  }
}
