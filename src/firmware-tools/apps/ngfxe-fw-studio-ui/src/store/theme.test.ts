// SPDX-License-Identifier: MPL-2.0
// The studio's half of the mode contract (`@ngfxe/ui-kit/theme`): its store reads and keeps the choice under the kit's
// two keys, which the emulator's page shares; a mode kept under the old key name is carried over.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { HUE_KEY, LEGACY_MODE_KEY, MODE_KEY, readAppearance } from "@ngfxe/ui-kit/theme";

import { createStudioStore } from "./store";

function prefsOf(stored: Map<string, string>) {
  return {
    get: (k: string) => stored.get(k) ?? null,
    set: (k: string, v: string) => {
      stored.set(k, v);
    },
  };
}

describe("the studio's mode and hue", () => {
  it("are the origin's: read from the kit's keys, kept under them, put on the document", () => {
    const stored = new Map<string, string>([
      [MODE_KEY, "light"],
      [HUE_KEY, "rose"],
    ]);
    const prefs = prefsOf(stored);
    const studio = createStudioStore({ send: () => undefined }, prefs);
    expect(studio.getState()).toMatchObject({ mode: "light", hue: "rose" });
    studio.getState().setMode("system");
    studio.getState().setHue("emerald");
    expect(document.documentElement.dataset).toMatchObject({ mode: "system", hue: "emerald" });
    expect(readAppearance(prefs.get)).toMatchObject({ mode: "system", hue: "emerald" });
  });

  it("carries a mode kept under the old key over to the new one", () => {
    const stored = new Map<string, string>([[LEGACY_MODE_KEY, "light"]]);
    const studio = createStudioStore({ send: () => undefined }, prefsOf(stored));
    expect(studio.getState().mode).toBe("light");
    expect(stored.get(MODE_KEY)).toBe("light");
  });

  it("is dark where none is kept, whatever the system's, and writes none: its page and its colour scheme say dark", () => {
    const stored = new Map<string, string>();
    const studio = createStudioStore({ send: () => undefined }, prefsOf(stored));
    expect(studio.getState().mode).toBe("dark");
    expect(stored.has(MODE_KEY)).toBe(false);
    const page = readFileSync(join(import.meta.dirname, "../../index.html"), "utf8");
    expect(page).toContain('<html lang="en" data-mode="dark">');
    expect(page).toContain('<meta name="color-scheme" content="dark" />');
  });

  it("is put on the page before its first frame by the app's own boot script", () => {
    const page = readFileSync(join(import.meta.dirname, "../../index.html"), "utf8");
    // a classic script in the head, ahead of the module: the mode kept shows from the first frame
    expect(page.indexOf('<script src="/appearance.js"></script>')).toBeGreaterThan(-1);
    expect(page.indexOf('<script src="/appearance.js"></script>')).toBeLessThan(page.indexOf('type="module"'));
    const ours = readFileSync(join(import.meta.dirname, "../../public/appearance.js"));
    const app = readFileSync(
      join(import.meta.dirname, "../../../../../emulator/apps/ngfxe-app-ui/public/appearance.js"),
    );
    expect(ours.equals(app)).toBe(true);
  });
});
