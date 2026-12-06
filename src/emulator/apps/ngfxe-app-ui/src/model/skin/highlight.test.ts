// SPDX-License-Identifier: MPL-2.0
// A held key on a picture is a translucent darkening, never an opaque block over its figures: the page's own tint, the
// same on every skin. Where the page's highlight token cannot be had, the key's shade inherits the hotspots'
// translucent fill and light edge, never SVG's initial paint (black, no edge). Its halo and glow are its edge's alone.
// No fallback in the app's stylesheets names a theme's variable: that fallback would never be reached.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { VARIABLES } from "@ngfxe/ui-tokens/names";

const SHEET = readFileSync(join(import.meta.dirname, "../../features/phone/face/Face.module.css"), "utf8");
/** Every theme's stylesheet as the build has it (the default's, and each a development build loads). */
const UI = join(import.meta.dirname, "../../../../../../shared/libs/ui");
const THEMES = readdirSync(UI)
  .filter((d) => d.startsWith("ngfxe-theme-"))
  .map((d) => readFileSync(join(UI, d, "generated/theme.css"), "utf8"));
/** Every variable a theme sets: the tokens' names, and each theme's stylesheet's own. */
const THEME_VARIABLES = new Set<string>([
  ...VARIABLES,
  ...THEMES.flatMap((css) => [...css.matchAll(/(--[a-zA-Z0-9-]+)\s*:/g)].map((m) => m[1] ?? "")),
]);
/** The app's own stylesheets, by their path under `src` (its modules and its globals). */
const SRC = join(import.meta.dirname, "../..");
const STYLESHEETS = (readdirSync(SRC, { recursive: true }) as string[])
  .filter((f) => f.endsWith(".css"))
  .map((f) => ({ f, css: readFileSync(join(SRC, f), "utf8") }));

/** A CSS rule's body by its selector, as the sheet writes it. */
function rule(selector: string): string {
  const at = SHEET.indexOf(`${selector} {`);
  expect(at, selector).toBeGreaterThanOrEqual(0);
  return SHEET.slice(at, SHEET.indexOf("}", at));
}

/** The alpha of an `rgb(r g b / a%)` colour. */
function alpha(css: string): number {
  const m = /\/\s*([\d.]+)%\s*\)/.exec(css);
  return m ? Number(m[1]) / 100 : 1;
}

describe("a held key's tint", () => {
  it("falls back to the hotspots' own translucent fill and light edge, never SVG's black", () => {
    // the hotspots' own paint the theme's plain sRGB pair (no colour function a browser might not read)
    const own = rule(".hotspots");
    expect(own).toContain("fill: var(--hl-safe-fill);");
    expect(own).toContain("stroke: var(--hl-safe-edge);");
    for (const theme of THEMES) {
      const fill = /--hl-safe-fill:\s*(rgb\([^)]*\));/.exec(theme)?.[1] ?? "";
      const edge = /--hl-safe-edge:\s*(rgb\([^)]*\));/.exec(theme)?.[1] ?? "";
      expect(alpha(fill)).toBeGreaterThan(0);
      expect(alpha(fill)).toBeLessThan(0.5);
      expect(edge).toMatch(/^rgb\(255 255 255 \//);
    }
    // the held and the hovered shade read the page's token and nothing else: what they cannot have, they inherit
    expect(rule(".hot[data-down] > .shade")).toContain("fill: var(--hl-press-fill);");
    expect(rule(".hot:hover > .shade")).toContain("fill: var(--hl-hover-fill);");
  });

  it("draws the halo and the glow from the key's edge alone, never under its tint", () => {
    // a filter on the tint casts the halo's shadow of it under it, inside the key: its figures darkened past the tint's
    for (const sel of [".shade", ".hot:hover > .shade", ".hot[data-down] > .shade"]) {
      expect(rule(sel), sel).not.toContain("filter");
    }
    for (const sel of [".hot:hover > .edge", ".hot:focus-visible > .edge", ".hot[data-down] > .edge"]) {
      expect(rule(sel), sel).toContain("filter: drop-shadow(");
    }
    expect(rule(".edge")).toContain("fill: none;");
  });

  it("names no theme's variable in a fallback read of the app's stylesheets: its fallback would never be reached", () => {
    const found = STYLESHEETS.flatMap(({ f, css }) =>
      [...css.matchAll(/var\(\s*(--[a-zA-Z0-9-]+)\s*,/g)].flatMap((m) =>
        THEME_VARIABLES.has(m[1] ?? "") ? [`${f}: ${m[1] ?? ""}`] : [],
      ),
    );
    expect(found).toEqual([]);
  });
});
