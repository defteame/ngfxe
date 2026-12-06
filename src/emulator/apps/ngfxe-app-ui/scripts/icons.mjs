// SPDX-License-Identifier: MPL-2.0
// The raster icons, drawn from the mark (`src/shared/brand/mark.ts`). `npm run icons` reads `public/favicon.svg` and
// writes:
// - the desktop app's `src/emulator/apps/ngfxe-desktop/icons/icon.ico` (16-256 px) and `icon.png` (512), and the same
//   two for the firmware studio (`src/firmware-tools/apps/ngfxe-fw-studio/icons/`);
// - `public/apple-touch-icon.png` (180, on white);
// - the web manifest's `public/icon-192.png` and `icon-512.png` (the mark alone) and `icon-maskable-512.png` (on white,
//   inside the mask's safe circle).
//
// `-- --check` compares the pixels read back, not the bytes, since Node's zlib may compress differently (the unit test
// checks them too). After changing the mark, run it and commit the eight files. Node strips the maker's TypeScript
// types itself (22.18 and later).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { constants, deflateSync, inflateSync } from "node:zlib";

import { iconsOf, imagesOfIco, rgbaOfPng } from "../src/shared/brand/mark.ts";

const app = join(import.meta.dirname, "..");
// the two programs' icons: the emulator's desktop app and the firmware studio
const desktop = join(app, "..", "ngfxe-desktop", "icons");
const studio = join(app, "..", "..", "..", "firmware-tools", "apps", "ngfxe-fw-studio", "icons");
const svg = readFileSync(join(app, "public", "favicon.svg"), "utf8");
const made = iconsOf(svg, (raw) => deflateSync(raw, { level: 9, strategy: constants.Z_DEFAULT_STRATEGY }));
const files = [
  { name: "src/emulator/apps/ngfxe-desktop/icons/icon.ico", path: join(desktop, "icon.ico"), bytes: made.ico },
  { name: "src/emulator/apps/ngfxe-desktop/icons/icon.png", path: join(desktop, "icon.png"), bytes: made.png },
  { name: "src/firmware-tools/apps/ngfxe-fw-studio/icons/icon.ico", path: join(studio, "icon.ico"), bytes: made.ico },
  { name: "src/firmware-tools/apps/ngfxe-fw-studio/icons/icon.png", path: join(studio, "icon.png"), bytes: made.png },
  {
    name: "src/emulator/apps/ngfxe-app-ui/public/apple-touch-icon.png",
    path: join(app, "public", "apple-touch-icon.png"),
    bytes: made.touch,
  },
  ...made.app.map(({ size, png }) => ({
    name: `src/emulator/apps/ngfxe-app-ui/public/icon-${size}.png`,
    path: join(app, "public", `icon-${size}.png`),
    bytes: png,
  })),
  {
    name: "src/emulator/apps/ngfxe-app-ui/public/icon-maskable-512.png",
    path: join(app, "public", "icon-maskable-512.png"),
    bytes: made.maskable,
  },
];

/** A file's pictures, read back: one for a PNG, an ICO's each with its size. */
function pictures(bytes) {
  const one = (png) => rgbaOfPng(png, (z) => inflateSync(z));
  if (bytes[0] === 0x89) return [{ size: 0, ...one(bytes) }];
  return imagesOfIco(bytes).map(({ size, png }) => ({ size, ...one(png) }));
}

const same = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

if (parseArgs({ options: { check: { type: "boolean" } } }).values.check) {
  let ok = true;
  for (const f of files) {
    let kept = null;
    try {
      kept = readFileSync(f.path);
    } catch {
      // no file yet
    }
    const want = pictures(f.bytes);
    const have = kept === null ? [] : pictures(kept);
    const held =
      have.length === want.length &&
      want.every(
        (w, i) =>
          have[i].size === w.size &&
          have[i].width === w.width &&
          have[i].height === w.height &&
          same(have[i].rgba, w.rgba),
      );
    ok &&= held;
    console.log(`icons: ${f.name} ${held ? "holds" : "does NOT hold"} what the maker draws`);
  }
  process.exit(ok ? 0 : 1);
}
for (const f of files) {
  writeFileSync(f.path, f.bytes);
  console.log(`icons: wrote ${f.name} — ${f.bytes.length} B`);
}
