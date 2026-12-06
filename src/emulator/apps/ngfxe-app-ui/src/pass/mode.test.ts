// SPDX-License-Identifier: MPL-2.0
// The access link's page in the app's colour mode: dark unless this browser keeps a choice (the app's key, else its
// older one), whatever the system's.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, it } from "vitest";

import { LEGACY_MODE_KEY, MODE_KEY, MODES } from "@ngfxe/ui-kit/theme-keys";

import { showMode } from "./page";

const PAGE = readFileSync(join(import.meta.dirname, "../../pass/index.html"), "utf8");

/** The page's `<html>` and colour scheme as `pass/index.html` has them, on the test's document. */
function fresh(): HTMLMetaElement {
  document.documentElement.dataset.mode = "dark";
  document.head.innerHTML = '<meta name="color-scheme" content="dark" />';
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (meta === null) throw new Error("no colour-scheme meta");
  return meta;
}

afterEach(() => {
  document.head.innerHTML = "";
  delete document.documentElement.dataset.mode;
});

describe("the access link's page's colour mode", () => {
  it("is dark as the page stands, whatever the system's: the system's light only where `system` is chosen", () => {
    expect(PAGE).toContain('<html lang="en" data-mode="dark">');
    expect(PAGE).toContain('<meta name="color-scheme" content="dark" />');
    // the root's own colours the dark ones; the light ones under a chosen light, or a chosen system on a light system
    const root = /:root \{([^}]*)\}/.exec(PAGE)?.[1] ?? "";
    expect(root).toContain("color-scheme: dark;");
    expect(root).toContain("--bg: #0e0e0e;");
    expect(PAGE).toMatch(/:root\[data-mode="light"\] \{\s*color-scheme: light;\s*--bg: #fafafa;/);
    expect(PAGE).toMatch(
      /@media \(prefers-color-scheme: light\) \{\s*:root\[data-mode="system"\] \{\s*color-scheme: light;\s*--bg: #fafafa;/,
    );
    expect(PAGE).not.toMatch(/prefers-color-scheme: dark/);
  });

  it("keeps dark where none is kept, or one it does not know", () => {
    const meta = fresh();
    expect(showMode(document, () => null)).toBe("dark");
    expect(document.documentElement.dataset.mode).toBe("dark");
    expect(meta.content).toBe("dark");
    expect(showMode(document, (k) => (k === MODE_KEY ? "sepia" : null))).toBe("dark");
    expect(meta.content).toBe("dark");
  });

  it("puts the mode chosen on the page, under the app's key, else its older one", () => {
    const meta = fresh();
    const want = { dark: "dark", light: "light", system: "light dark" } as const;
    for (const mode of MODES) {
      expect(showMode(document, (k) => (k === MODE_KEY ? mode : null))).toBe(mode);
      expect(document.documentElement.dataset.mode).toBe(mode);
      expect(meta.content).toBe(want[mode]);
    }
    expect(showMode(document, (k) => (k === LEGACY_MODE_KEY ? "light" : null))).toBe("light");
    const kept: Record<string, string> = { [MODE_KEY]: "dark", [LEGACY_MODE_KEY]: "light" };
    expect(showMode(document, (k) => kept[k] ?? null)).toBe("dark");
  });
});
