// SPDX-License-Identifier: MPL-2.0
// The scroll fades (`./styles.css`'s `scroll-fade` and `scroll-fade-x`), checked on the CSS Tailwind writes for them:
// all of it under `@supports (animation-timeline: scroll())`, since an engine without scroll-driven animations would
// run the fades on the document's timeline and keep a list faded at its top.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

import { compile } from "tailwindcss";
import { describe, expect, it } from "vitest";

const require = createRequire(import.meta.url);
const utilities = require.resolve("tailwindcss/utilities.css");

/** The `@utility <name> { … }` block of the kit's sheet, as written. */
function utilityBlock(name: string): string {
  const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const start = sheet.indexOf(`@utility ${name} {`);
  expect(start).toBeGreaterThanOrEqual(0);
  let depth = 0;
  for (let i = sheet.indexOf("{", start); i < sheet.length; i++) {
    if (sheet[i] === "{") depth++;
    else if (sheet[i] === "}" && --depth === 0) return sheet.slice(start, i + 1);
  }
  throw new Error("the scroll-fade utility never closes");
}

describe.each(["scroll-fade", "scroll-fade-x"])("the scroll fade %s", (name) => {
  it("draws only where the browser has scroll-driven animations", async () => {
    const c = await compile(`@import "tailwindcss/utilities";\n${utilityBlock(name)}`, {
      base: ".",
      loadStylesheet: (_id: string, base: string) =>
        Promise.resolve({ path: utilities, base, content: readFileSync(utilities, "utf8") }),
    });
    const css = c.build([name]);
    const at = css.indexOf("@supports (animation-timeline: scroll())");
    expect(at, css).toBeGreaterThanOrEqual(0);
    // the guard's block, and the rest of the sheet: every declaration of the fade in the one, none in the other
    let depth = 0;
    let end = at;
    for (let i = css.indexOf("{", at); i < css.length; i++) {
      if (css[i] === "{") depth++;
      else if (css[i] === "}" && --depth === 0) {
        end = i + 1;
        break;
      }
    }
    const inside = css.slice(at, end);
    const outside = css.slice(0, at) + css.slice(end);
    for (const d of ["mask-image", "animation-name", "animation-timeline", "animation-duration: auto"])
      expect(inside, d).toContain(d);
    expect(outside).not.toMatch(/mask-image|animation/);
  });
});
