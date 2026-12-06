// SPDX-License-Identifier: MPL-2.0
// The hit bands of the recipe (`./interactive.ts`), held at the CSS Tailwind writes for them: a link's in a line of
// words reaches a target's height from its line, centred; a small item's (`item`) reaches a target's height only where
// a finger can touch (`--spacing-hit` above 0), its own box alone under a fine pointer, and never wider than itself.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

import { compile } from "tailwindcss";
import { describe, expect, it } from "vitest";

import { interactive } from "./interactive";

const require = createRequire(import.meta.url);
const utilities = require.resolve("tailwindcss/utilities.css");

/** The CSS Tailwind writes for `classes` (its utilities alone), its whitespace made single. */
async function css(classes: string): Promise<string> {
  const c = await compile('@import "tailwindcss/utilities";', {
    base: ".",
    loadStylesheet: (_id: string, base: string) =>
      Promise.resolve({ path: utilities, base, content: readFileSync(utilities, "utf8") }),
  });
  return c.build(classes.split(/\s+/)).replace(/\s+/g, " ");
}

describe("the hit bands", () => {
  it("a link's: a target's height from its line, centred, a little to each side", async () => {
    const out = await css(interactive({ hit: "text" }));
    expect(out).toContain("height: max(100%, var(--text-note--line-height) + 2 * var(--spacing-hit-text))");
    expect(out).toContain("top: min(0px, 50% - var(--text-note--line-height) / 2 - var(--spacing-hit-text))");
  });

  it("a small item's: a target's height where a finger can touch, its own box under a fine pointer, no wider", async () => {
    const out = await css(interactive({ hit: "item" }));
    // `--spacing-hit` is 0 under a fine pointer alone: the band is then the item's own box (`100%`)
    expect(out).toContain("height: max(100%, min(var(--spacing-target), 100% + 1000 * var(--spacing-hit)))");
    expect(interactive({ hit: "item" }).split(/\s+/)).toContain("after:inset-x-0");
    expect(out).toContain("top: calc(1 / 2 * 100%)");
  });
});
