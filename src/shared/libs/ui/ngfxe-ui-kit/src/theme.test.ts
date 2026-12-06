// SPDX-License-Identifier: MPL-2.0
// The appearance every page keeps (`./theme.ts`): the storage keys, an unknown value read as none, a mode or hue under
// its old key carried over, a density chosen or the device's, a theme's id; a choice applied to the document; a
// development build's registry found by its hook, none in a release build.

import { afterEach, describe, expect, it } from "vitest";

import {
  applyAppearance,
  DENSITY_KEY,
  HUE_KEY,
  HUES,
  LEGACY_HUE_KEY,
  LEGACY_MODE_KEY,
  MODE_KEY,
  MODES,
  readAppearance,
  REGISTRY_HOOK,
  themeRegistry,
  UI_THEME_KEY,
} from "./theme";

const DEFAULTS = { mode: "dark", hue: null, density: "auto", theme: "default" };

afterEach(() => {
  Reflect.deleteProperty(globalThis, REGISTRY_HOOK);
});

describe("the appearance", () => {
  it("is dark, the theme's own hue, the device's density and the default theme until chosen; an unknown word is no choice", () => {
    const kept = new Map<string, string>();
    const get = (k: string) => kept.get(k) ?? null;
    expect(readAppearance(get)).toEqual(DEFAULTS);
    for (const mode of MODES) {
      for (const hue of HUES) {
        kept.set(MODE_KEY, mode);
        kept.set(HUE_KEY, hue);
        expect(readAppearance(get)).toMatchObject({ mode, hue });
      }
    }
    kept.set(DENSITY_KEY, "compact");
    kept.set(UI_THEME_KEY, "odd");
    expect(readAppearance(get)).toMatchObject({ density: "compact", theme: "odd" });
    kept.set(MODE_KEY, "sepia");
    kept.set(HUE_KEY, "");
    kept.set(DENSITY_KEY, "tiny");
    kept.set(UI_THEME_KEY, "../evil");
    expect(readAppearance(get)).toEqual(DEFAULTS);
  });

  it("carries a mode kept under its old key over to its own, once; the own key wins", () => {
    const kept = new Map<string, string>([[LEGACY_MODE_KEY, "light"]]);
    const get = (k: string) => kept.get(k) ?? null;
    const put = (k: string, v: string) => {
      kept.set(k, v);
    };
    // read without a writer: the old key's choice, nothing written
    expect(readAppearance(get).mode).toBe("light");
    expect(kept.has(MODE_KEY)).toBe(false);
    // with one: kept under the new key
    expect(readAppearance(get, put).mode).toBe("light");
    expect(kept.get(MODE_KEY)).toBe("light");
    // a later choice under the new key is the one read, whatever the old key still says
    kept.set(MODE_KEY, "system");
    expect(readAppearance(get, put).mode).toBe("system");
    // an old key's value that is no mode is no choice
    const other = new Map<string, string>([[LEGACY_MODE_KEY, "graphite"]]);
    const writes: string[] = [];
    expect(
      readAppearance(
        (k) => other.get(k) ?? null,
        (k) => writes.push(k),
      ).mode,
    ).toBe("dark");
    expect(writes).toEqual([]);
  });

  it("carries a hue kept under its old key (`ngfxe.accent`) over to its own", () => {
    const kept = new Map<string, string>([[LEGACY_HUE_KEY, "rose"]]);
    const get = (k: string) => kept.get(k) ?? null;
    const put = (k: string, v: string) => {
      kept.set(k, v);
    };
    expect(readAppearance(get, put)).toMatchObject({ mode: "dark", hue: "rose" });
    expect(kept.get(HUE_KEY)).toBe("rose");
    kept.set(HUE_KEY, "amber");
    expect(readAppearance(get, put).hue).toBe("amber");
  });

  it("goes on the document's root; the theme's own hue and the device's density are no attribute", () => {
    const root = document.createElement("div");
    applyAppearance({ mode: "light" }, root);
    expect(root.dataset).toMatchObject({ mode: "light" });
    expect(root.dataset.hue).toBeUndefined();
    expect(root.dataset.theme).toBeUndefined();
    expect(root.dataset.accent).toBeUndefined();
    applyAppearance({ hue: "amber", density: "comfortable" }, root);
    expect(root.dataset).toMatchObject({ mode: "light", hue: "amber", density: "comfortable" });
    applyAppearance({ density: "auto" }, root);
    expect(root.dataset.density).toBeUndefined();
    applyAppearance({ hue: null }, root);
    expect(root.dataset.hue).toBeUndefined();
    expect(root.dataset.mode).toBe("light");
  });

  it("finds a development build's themes by their hook, none in a release build", () => {
    expect(themeRegistry()).toBeNull();
    (globalThis as Record<string, unknown>)[REGISTRY_HOOK] = { themes: "no" };
    expect(themeRegistry()).toBeNull();
    const reg = { themes: [{ id: "default", name: "Monolith" }], load: () => Promise.resolve() };
    (globalThis as Record<string, unknown>)[REGISTRY_HOOK] = reg;
    expect(themeRegistry()).toBe(reg);
  });
});
