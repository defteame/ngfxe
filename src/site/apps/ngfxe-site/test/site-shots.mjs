// SPDX-License-Identifier: MPL-2.0
// The landing site's screenshots for review: its one page, whole, at a run of windows, under a mouse and a finger,
// as built (always dark: the page has no setting to read), each `landing__<width>__<pointer>__dark.png` beside a line
// of what it shows; its outline drawn to its end, since the drawing's motion is reduced to its last frame. Then its
// links in their states, each a strip (the shot matrix's `stripFor`: at rest, under the pointer, with the keyboard's
// focus, held), `STRIPS`, its findings in the JSON beside it. Headless Chrome over the DevTools Protocol
// (`tools/browser/cdp.mjs`, `tools/browser/shoot.mjs`), a fresh profile each window. The shared
// `tools/browser/shot-diff.mjs` compares a run with its baseline.
//
//   node test/site-shots.mjs --dir DIST --out DIR [--widths W,…] [--pointers mouse,finger]
//   node test/site-shots.mjs --url URL --out DIR [same options]
//
// - `--dir`: a web build's folder (`cargo xtask web --out DIST`: the site in its `site/`), served here with its own
//   headers; `--url`: the page already served.
// - `--widths`: of `tools/browser/shoot.mjs`'s windows (360, 390, 430, 820, 1024, 1440, 1920 and turned by default).

import { mkdirSync } from "node:fs";

import { launch } from "../../../../../tools/browser/cdp.mjs";
import { serveDir, shotPage, windowArgs, windowsOf } from "../../../../../tools/browser/shoot.mjs";
import { stripFor } from "../../../../../tools/browser/strips.mjs";

/** The links shot in their states: the page's first (a primary button), the web app's (a secondary one) and a link of
 *  the foot's (words underlined). */
const STRIPS = [
  ["strip-try", 'a[data-link="try"]'],
  ["strip-web-app", 'a[data-link="launch"]'],
  ["strip-notice", 'a[data-link="notice"]'],
];

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const list = (name, dflt) => (opt(name) ?? dflt).split(",").filter((s) => s !== "");
const out = opt("--out");
const dir = opt("--dir");
if (!out || (!dir && !opt("--url"))) {
  console.error(
    "usage: node test/site-shots.mjs --dir DIST|--url URL --out DIR [--widths W,…] [--pointers mouse,finger]",
  );
  process.exit(2);
}
mkdirSync(out, { recursive: true });
const windows = windowsOf(
  list("--widths", "360,390,430,820,1024,1440,1920,turned"),
  list("--pointers", "mouse,finger"),
  ["dark"],
);

const served = dir ? await serveDir(dir) : null;
const url = served ? new URL("site/", served.url).href : opt("--url");
let failed = 0;
try {
  for (const ctx of windows) {
    const b = await launch({ args: windowArgs(ctx) });
    try {
      const p = await shotPage(b, ctx);
      await p.go(url, "main, body > *");
      // the outline's drawing at its end (its last frame under reduced motion), the wordmark's cells drawn
      await p.eval("new Promise((ok) => setTimeout(() => ok(true), 400))");
      const name = await p.keep(out, "landing", { whole: true });
      const facts = await p.eval(`(() => {
        const nav = document.querySelector("nav");
        const r = nav?.getBoundingClientRect();
        return { scrolls: document.documentElement.scrollWidth > innerWidth, nav: r ? Math.round(r.width) : null };
      })()`);
      console.log(`site-shots: ${name}: ${facts.scrolls ? "scrolls sideways; " : ""}the start's links ${facts.nav} px`);
      if (facts.scrolls) failed++;
      for (const [state, sel] of STRIPS) {
        const s = await stripFor(p, ctx, sel);
        if (s === null) {
          failed++;
          console.log(`site-shots: ${state} ${ctx.size} ${ctx.pointer}: no ${sel} in sight`);
          continue;
        }
        const kept = p.keepPicture(out, state, s.png, { control: s.label, cells: s.cells, checks: s.checks });
        const said = s.checks.map((c) => `${c.rule}: ${c.detail}`).join("; ");
        console.log(`site-shots: ${kept}${said ? `: ${said}` : ""}`);
      }
    } catch (e) {
      failed++;
      console.log(`site-shots: ${ctx.size} ${ctx.pointer}: ${String(e.message ?? e).split("\n")[0]}`);
    } finally {
      await b.close();
    }
  }
} finally {
  await served?.close();
}
process.exit(failed > 0 ? 1 : 0);
