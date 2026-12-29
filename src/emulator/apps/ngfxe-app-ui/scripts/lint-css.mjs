// SPDX-License-Identifier: MPL-2.0
// The style sheets' rules (`npm run lint:css`, part of `npm run check`):
// - every sheet starts with its SPDX line;
// - one entry sheet, `src/styles/globals.css`, imports the UI kit's sheet (which imports Tailwind once: a second import
//   would emit the utilities twice) and alone uses `@apply`, `@theme` and `@custom-variant`;
// - every other sheet is a CSS module (the phone's face);
// - a CSS module defines each class in one top-level rule: a second `.bar { … }` silently restyles the first one's
//   elements;
// - the emulator's buttons in a phone's bar have their sizes from the bar's own sheet alone, one for every phone.
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

const root = join(import.meta.dirname, "..", "src");
const ENTRY = "styles/globals.css";
const BAR = "features/phone/shell/PhoneBar.module.css";
const BAR_BUTTON = /\[data-(?:stage-view|menu-toggle|pose-switch)\b/;
const SIZE =
  /(?:^|[;\s-])(?:width|height|inline-size|block-size|flex(?:-basis)?|padding|margin|font(?:-size)?|scale)[\w-]*\s*:/;

function* sheets(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* sheets(p);
    else if (e.name.endsWith(".css")) yield p;
  }
}

/** The selectors of a sheet's top-level rules (outside @media, @container, @keyframes). */
function topLevelSelectors(css) {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const out = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "{") {
      if (depth === 0) out.push(text.slice(start, i).trim());
      depth++;
    } else if (c === "}") {
      depth--;
      if (depth === 0) start = i + 1;
    } else if (c === ";" && depth === 0) {
      start = i + 1;
    }
  }
  return out.filter((s) => !s.startsWith("@"));
}

const problems = [];
let n = 0;
let entry = false;
for (const path of sheets(root)) {
  n++;
  const name = relative(root, path).replaceAll("\\", "/");
  const css = readFileSync(path, "utf8");
  if (css.split("\n", 1)[0] !== "/* SPDX-License-Identifier: MPL-2.0 */") problems.push(`${name}: no SPDX first line`);
  const code = css.replace(/\/\*[\s\S]*?\*\//g, "");
  if (name !== BAR)
    for (const [, sel, body] of code.matchAll(/([^{};]+)\{([^{}]*)\}/g))
      if (BAR_BUTTON.test(sel) && SIZE.test(body))
        problems.push(`${name}: ${sel.trim()} has a size here, which is ${BAR}'s`);
  const tailwind = /@import\s+["']tailwindcss["']/.test(code);
  // the kit's sheet imports Tailwind, so the entry gets it through the kit
  const kit = /@import\s+["']@ngfxe\/ui-kit\/styles\.css["']/.test(code);
  if (name === ENTRY) {
    entry = true;
    if (!kit) problems.push(`${name}: the entry sheet does not import the UI kit's (and so Tailwind)`);
    if (tailwind) problems.push(`${name}: imports Tailwind itself (the UI kit's sheet does, once)`);
    continue;
  }
  if (tailwind) problems.push(`${name}: imports Tailwind again (only ${ENTRY} does)`);
  if (/@(apply|theme|custom-variant)\b/.test(code))
    problems.push(`${name}: @apply, @theme and variants are ${ENTRY}'s`);
  if (!path.endsWith(".module.css")) {
    problems.push(
      `${name}: a plain sheet beside ${ENTRY} (the app's styles are Tailwind's; a component's own is a module)`,
    );
    continue;
  }
  const seen = new Map();
  // only rules of the class alone count: a group (`.a, .b { … }`) shares declarations by design
  for (const sel of topLevelSelectors(css)) {
    if (/^\.[A-Za-z][\w-]*$/.test(sel)) seen.set(sel, (seen.get(sel) ?? 0) + 1);
  }
  for (const [cls, count] of seen)
    if (count > 1) problems.push(`${name}: ${cls} is defined in ${count} top-level rules`);
}
if (!entry) problems.push(`no ${ENTRY}`);
for (const p of problems) console.error(`lint-css: ${p}`);
console.log(`lint-css: ${n} sheets, ${problems.length} problem(s)`);
process.exit(problems.length === 0 ? 0 : 1);
