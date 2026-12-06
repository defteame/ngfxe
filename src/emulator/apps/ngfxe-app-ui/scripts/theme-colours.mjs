// SPDX-License-Identifier: MPL-2.0
// The browser's bars before the page runs (`npm run colours`; `--check` in `npm run static`): `index.html`'s
// `<meta name="theme-color">` and the web manifest's `theme_color` and `background_color` are the default theme's
// dark-mode `--background` (the first mode shown), written from `@ngfxe/theme-default/meta`. Once the page runs, the
// kit's `ThemeProvider` updates the meta tag with the theme.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { THEME_COLOURS } from "@ngfxe/theme-default/meta";

const app = join(import.meta.dirname, "..");
const check = parseArgs({ options: { check: { type: "boolean" } } }).values.check === true;
const colour = THEME_COLOURS.dark;

/** Each file, and `edit`, which returns its expected text from the current one. */
const files = [
  {
    path: join(app, "index.html"),
    edit: (t) => t.replace(/(<meta name="theme-color" content=")[^"]*(" \/>)/, `$1${colour}$2`),
  },
  {
    path: join(app, "public", "manifest.webmanifest"),
    edit: (t) =>
      t
        .replace(/("theme_color": ")[^"]*(")/, `$1${colour}$2`)
        .replace(/("background_color": ")[^"]*(")/, `$1${colour}$2`),
  },
];

let stale = 0;
for (const f of files) {
  const now = readFileSync(f.path, "utf8");
  const want = f.edit(now);
  if (now === want) continue;
  if (check) {
    console.error(`colours: ${f.path} is not in the theme's colours: run \`npm run colours\``);
    stale++;
  } else {
    writeFileSync(f.path, want);
    console.warn(`colours: wrote ${f.path}`);
  }
}
if (stale > 0) process.exit(1);
