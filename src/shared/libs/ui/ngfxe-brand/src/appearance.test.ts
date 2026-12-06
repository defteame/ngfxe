// SPDX-License-Identifier: MPL-2.0
// The appearance commands (`./appearance.tsx`): the menu's mode and hue, its density only in a development build; a
// page's palette gets the mode and hue alone, from the page's own state.

import { describe, expect, it } from "vitest";

import { itemsFor, titleOf } from "@ngfxe/ui-kit/registry";
import type { ThemeState } from "@ngfxe/ui-kit/ThemeProvider";
import { APPEARANCE, modeAndHueIn, type ModeAndHue } from "./appearance";

/** A theme's stage rule (the entries carry one; these commands read none of it). */
const STAGE = { default: "minimal", lights: [] } as const;

const theme = (patch: Partial<ThemeState> = {}): ThemeState & { done: string[] } => {
  const done: string[] = [];
  return {
    mode: "dark",
    hue: "blue",
    hueChosen: false,
    density: "auto",
    theme: "default",
    // a release build registers no theme
    themes: [],
    setMode: (m) => done.push(`mode ${m}`),
    setHue: (h) => done.push(`hue ${h}`),
    setDensity: (d) => done.push(`density ${d}`),
    setTheme: (id) => done.push(`theme ${id}`),
    ...patch,
    done,
  };
};

describe("the appearance's commands", () => {
  it("are the mode and the hue in a release build's menu, the one in force marked", () => {
    const placed = itemsFor("menu", theme(), APPEARANCE);
    expect(placed.map((g) => g.label)).toEqual(["Theme", "Accent"]);
    expect(placed.flatMap((g) => g.items.filter((i) => i.on === true).map((i) => i.id))).toEqual([
      "theme-dark",
      "accent-blue",
    ]);
  });

  it("add the density in a development build, which registers its theme", () => {
    const t = theme({ themes: [{ id: "default", name: "Default", stage: STAGE }] });
    const placed = itemsFor("menu", t, APPEARANCE);
    expect(placed.map((g) => g.label)).toEqual(["Theme", "Accent", "Density"]);
    placed[2]?.items.find((i) => i.id === "density-compact")?.run();
    expect(t.done).toEqual(["density compact"]);
  });

  it("stand in a page's palette as the mode's and the hue's alone, their words standing alone, run on its state", () => {
    const done: string[] = [];
    const page: ModeAndHue = {
      mode: "light",
      hue: "amber",
      setMode: (m) => done.push(`mode ${m}`),
      setHue: (h) => done.push(`hue ${h}`),
    };
    const placed = itemsFor(
      "palette",
      { page },
      modeAndHueIn((c: { page: ModeAndHue }) => c.page, ["palette"]),
    );
    expect(placed.flatMap((g) => g.items.map((i) => titleOf(g, i)))).toEqual([
      "Theme: dark",
      "Theme: light",
      "Theme: system",
      "Accent: Blue",
      "Accent: Violet",
      "Accent: Emerald",
      "Accent: Amber",
      "Accent: Rose",
      "Accent: Graphite",
    ]);
    placed[0]?.items[0]?.run();
    placed[1]?.items[0]?.run();
    expect(done).toEqual(["mode dark", "hue blue"]);
  });
});
