// SPDX-License-Identifier: MPL-2.0
// Draws the picture a shared link shows (`public/preview.png`, `src/render.tsx`'s PREVIEW): the landing page's own
// outline of the phone with the wordmark on its screen, without the page's words, so that a changed word leaves the
// picture right. No photograph and no phone's screen is in it. A chat shows it some 400 px wide, a third of its size,
// so the wordmark is larger on the screen than the page's and the lines are thicker and lighter. Run again after a
// change of the outline or the wordmark, and look at the result, small too. Headless Chrome over the DevTools Protocol
// (`tools/browser/cdp.mjs`).
//
//   node test/preview-picture.mjs --url URL [--out FILE]
//
// - `--url`: the page, served (`npm run dev -w ngfxe-site`).

import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { launch } from "../../../../../tools/browser/cdp.mjs";
import { shotPage, windowArgs } from "../../../../../tools/browser/shoot.mjs";

/** The picture's size: `src/render.tsx`'s PREVIEW. */
const [WIDTH, HEIGHT] = [1200, 630];
/** The phone's height on it: its screen and the keys' first rows in sight, the rest below the edge. */
const PHONE = 1480;
/** A cell of the wordmark, in pixels: the word is 27 of them wide. */
const CELL = 12;
/** The page with the outline and the wordmark alone, the phone's screen in the middle. */
const STYLE = `
  .landing { --phone-h: ${PHONE}px !important; height: ${HEIGHT}px; min-height: 0; }
  .landing-main { padding-top: calc(${HEIGHT / 2}px - 0.13517 * var(--phone-h)) !important; }
  .landing-about, nav, footer, [data-runs] { display: none !important; }
  .wordmark { --cell: ${CELL}px !important; }
  .landing-outline { color: var(--muted-foreground) !important; opacity: 0.75; }
  [data-outline] path { stroke-width: 2.5px !important; }
`;

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const url = opt("--url");
if (!url) {
  console.error("usage: node test/preview-picture.mjs --url URL [--out FILE]");
  process.exit(2);
}
const out = opt("--out", fileURLToPath(new URL("../public/preview.png", import.meta.url)));

const ctx = { width: WIDTH, height: HEIGHT, dpr: 1, finger: false };
const b = await launch({ args: windowArgs(ctx) });
try {
  const p = await shotPage(b, ctx);
  await p.go(url, "[data-outline]");
  await p.eval(
    `document.head.append(Object.assign(document.createElement("style"), { textContent: ${JSON.stringify(STYLE)} }))`,
  );
  await p.eval("new Promise((ok) => setTimeout(() => ok(true), 400))");
  const { data } = await p.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(out, Buffer.from(data, "base64"));
  console.log(`preview-picture: ${out}`);
} finally {
  await b.close();
}
