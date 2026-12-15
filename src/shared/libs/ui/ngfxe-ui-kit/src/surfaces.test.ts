// SPDX-License-Identifier: MPL-2.0
// The surfaces (`./styles.css`'s `[data-surface]` rules) held to the token contract's `SURFACES`, whose pairs the
// theme checks judge: each surface declares again exactly the tokens the contract names, each with its value.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { SURFACES } from "@ngfxe/ui-tokens/schema";
import { describe, expect, it } from "vitest";

/** A surface's rule in the kit's sheet: its custom properties, each with what it reads. */
function declared(surface: string): Record<string, string> {
  const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const head = `[data-surface="${surface}"] {`;
  const start = sheet.indexOf(head);
  expect(start, head).toBeGreaterThanOrEqual(0);
  const body = sheet.slice(start + head.length, sheet.indexOf("}", start));
  const pairs = [...body.matchAll(/--([\w-]+):\s*var\(--([\w-]+)\);/g)].map((m): [string, string] => [
    m[1] ?? "",
    m[2] ?? "",
  ]);
  return Object.fromEntries(pairs);
}

describe("the surfaces", () => {
  it("each declare again the tokens the contract names, as it names them", () => {
    for (const [surface, s] of Object.entries(SURFACES)) expect(declared(surface), surface).toEqual(s.tokens);
  });

  it("a floating surface stands its cards on its own fill, a chosen one's tint mixed into it", () => {
    const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
    const rule = /\[data-slot="popover-content"\] \{([^}]*)\}/.exec(sheet)?.[1] ?? "";
    expect(rule.trim().split(/\n\s*/)).toEqual([
      "--card: var(--popover);",
      "--selected-card: var(--selected-popover);",
    ]);
  });

  it("the well draws its own ground", () => {
    const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
    expect(sheet).toMatch(/\[data-surface="well"\] \{\n\s+background-color: var\(--menu-well\);/);
  });
});
