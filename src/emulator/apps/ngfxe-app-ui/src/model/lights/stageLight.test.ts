// SPDX-License-Identifier: MPL-2.0
// The stage light as the person set it: the two values kept and read back with their range and steps; nothing put on
// the stage at the defaults; the sheet's halo from the two properties, off at no strength, recoloured only when asked
// and where the browser can.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import theme from "@ngfxe/theme-default";
import { describe, expect, it } from "vitest";

import {
  applyLight,
  isDefaultLight,
  LIGHT_DEFAULT,
  LIGHT_MAX,
  lightOf,
  lightValue,
  percent,
  previewLight,
  SATURATION_KEY,
  STRENGTH_KEY,
} from "./stageLight";

describe("the stage's light, kept", () => {
  it("is today's unless set: 100 % and 100 %", () => {
    expect(lightOf(null, null)).toEqual({ strength: 1, saturation: 1 });
    expect(LIGHT_DEFAULT).toEqual({ strength: 1, saturation: 1 });
    expect(isDefaultLight(lightOf(null, null))).toBe(true);
    expect(isDefaultLight({ strength: 1, saturation: 0.95 })).toBe(false);
    // the keys are the stage's, as its setting's is — the light's, not the screen's sample's
    expect([STRENGTH_KEY, SATURATION_KEY]).toEqual(["ngfxe.stage.strength", "ngfxe.stage.saturation"]);
  });

  it("reads back percentages, within 0 to 200 % on steps of 5 — anything else is today's", () => {
    expect(lightOf("120", "35")).toEqual({ strength: 1.2, saturation: 0.35 });
    expect(lightOf("0", "200")).toEqual({ strength: 0, saturation: 2 });
    expect(lightOf("999", "-4")).toEqual({ strength: LIGHT_MAX, saturation: 0 });
    expect(lightOf("123", "7")).toEqual({ strength: 1.25, saturation: 0.05 });
    expect(lightOf("strong", "")).toEqual({ strength: 1, saturation: 1 });
    expect(lightValue(Number.NaN)).toBe(1);
    expect(lightValue(0.524)).toBe(0.5);
    expect(lightValue(1.975)).toBe(2);
    expect(percent(1.2)).toBe("120 %");
    expect(percent(0)).toBe("0 %");
  });
});

describe("the light on a stage", () => {
  const stage = () => {
    const el = document.createElement("div");
    el.dataset.stageLights = "";
    return el;
  };

  it("writes nothing at the defaults: the sheet's own values stand", () => {
    const el = stage();
    applyLight(el, LIGHT_DEFAULT);
    expect(el.getAttribute("style") ?? "").toBe("");
    expect(el.hasAttribute("data-light-off")).toBe(false);
    expect(el.hasAttribute("data-light-recoloured")).toBe(false);
  });

  it("writes each property where it is not today's, and takes it away when it is again", () => {
    const el = stage();
    applyLight(el, { strength: 1.5, saturation: 1 });
    expect(el.style.getPropertyValue("--stage-light-strength")).toBe("1.5");
    expect(el.style.getPropertyValue("--stage-light-saturation")).toBe("");
    expect(el.hasAttribute("data-light-recoloured")).toBe(false);
    applyLight(el, { strength: 1.5, saturation: 0.4 });
    expect(el.style.getPropertyValue("--stage-light-saturation")).toBe("0.4");
    // less coloured, or more: the sheet makes the zones' colours anew each way its own
    expect(el.getAttribute("data-light-recoloured")).toBe("less");
    applyLight(el, { strength: 1.5, saturation: 1.6 });
    expect(el.getAttribute("data-light-recoloured")).toBe("more");
    applyLight(el, LIGHT_DEFAULT);
    expect(el.style.getPropertyValue("--stage-light-strength")).toBe("");
    expect(el.style.getPropertyValue("--stage-light-saturation")).toBe("");
    expect(el.hasAttribute("data-light-recoloured")).toBe(false);
  });

  it("marks a light of no strength: the stage is then Minimal's", () => {
    const el = stage();
    applyLight(el, { strength: 0, saturation: 1 });
    expect(el.style.getPropertyValue("--stage-light-strength")).toBe("0");
    expect(el.hasAttribute("data-light-off")).toBe(true);
    applyLight(el, { strength: 0.05, saturation: 1 });
    expect(el.hasAttribute("data-light-off")).toBe(false);
  });

  it("shows a light on every stage of the page as a slider moves", () => {
    const a = stage();
    const b = stage();
    document.body.append(a, b);
    try {
      previewLight({ strength: 2, saturation: 0 });
      for (const el of [a, b]) {
        expect(el.style.getPropertyValue("--stage-light-strength")).toBe("2");
        expect(el.style.getPropertyValue("--stage-light-saturation")).toBe("0");
      }
    } finally {
      a.remove();
      b.remove();
    }
  });
});

describe("the sheet's light", () => {
  const sheet = readFileSync(join(import.meta.dirname, "..", "..", "styles", "globals.css"), "utf8").replace(
    /\s+/g,
    " ",
  );

  it("has the two properties at 1 on the stage: the defaults change no value", () => {
    expect(sheet).toContain(
      ".stage { --halo-reach: calc(var(--aw) * 0.95); --stage-light-strength: 1; --stage-light-saturation: 1; }",
    );
    // a zone's light: the theme's own, times the strength
    expect(sheet).toContain("--halo-light: calc(var(--stage-ambient) * var(--stage-light-strength));");
    const rule = /\.stage-halo \{([^}]*)\}/.exec(sheet)?.[1] ?? "";
    for (const z of ["top", "right", "bottom", "left", "centre"]) {
      // the zone's colour as sampled, unless the light is recoloured
      expect(rule).toContain(`--s-${z}: var(--c-${z});`);
      expect(rule).toContain(
        `--l-${z}: color-mix( in oklab, var(--s-${z}) calc(var(--halo-light) * (1 + (var(--k-${z}) - 1) * var(--stage-ambient-lift)) * 100%), transparent );`,
      );
    }
    // the theme's own strength is untouched (light and dark)
    expect([theme.light["stage-ambient"], theme.dark["stage-ambient"]].map(Number)).toEqual([0.3, 0.22]);
  });

  it("recolours the zones only when asked, and only where the browser has relative colours", () => {
    const block = /@supports \(color: oklch\(from red l c h\)\) \{(.*?\}) \}/.exec(sheet)?.[1] ?? "";
    // less coloured: the chroma scaled at the colour's own lightness
    const less = /\.stage\[data-light-recoloured="less"\] \.stage-halo \{([^}]*)\}/.exec(block)?.[1] ?? "";
    // more: its white taken away, three quarters of it at twice — inside the gamut by construction
    const more = /\.stage\[data-light-recoloured="more"\] \.stage-halo \{([^}]*)\}/.exec(block)?.[1] ?? "";
    expect(more).toContain("--halo-white: calc(1 - 0.75 * (var(--stage-light-saturation) - 1));");
    for (const z of ["top", "right", "bottom", "left", "centre"]) {
      expect(less).toContain(`--s-${z}: oklch(from var(--c-${z}) l calc(c * var(--stage-light-saturation)) h);`);
      expect(more).toContain(`--s-${z}: hwb(from var(--c-${z}) h calc(w * var(--halo-white)) b);`);
    }
    // no rule recolours a light that is the picture's own
    expect(sheet).not.toMatch(/\[data-light-recoloured\] \.stage-halo/);
  });

  it("shows no light at no strength — Minimal's stage, its dither where the floor is", () => {
    expect(sheet).toContain(':root[data-stage="dynamic"] .stage[data-light-off] .stage-ambient { display: none; }');
    expect(sheet).toContain(':root[data-stage="dynamic"] .stage[data-lit]:not([data-light-off]) .stage-dither {');
  });

  it("has no animation and no transition of the light", () => {
    const from = sheet.indexOf(".stage {");
    const to = sheet.indexOf(".menu-well {");
    expect(sheet.slice(from, to)).not.toMatch(/animation|transition/);
  });
});
