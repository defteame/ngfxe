// SPDX-License-Identifier: MPL-2.0
// The contract, the compiler and the checks: every theme beside this package passes them and its generated files are
// what it makes; the checks catch what they are for (a value missing, a tinted surface, words too faint); a colour is
// read as CSS reads it; a scoped theme's selectors sit inside its attribute.

import { describe, expect, it } from "vitest";

import { checkComplete, checkContrast, checkNeutral, checkStage, checkSteps, checkTheme } from "./check.ts";
import { contrast, over, parseColour, toHex, type Lab } from "./color.ts";
import {
  compileContract,
  compileMeta,
  compileNames,
  compileTheme,
  fontNames,
  scopeSelector,
  themeColours,
  utilityName,
} from "./compile.ts";
import { outputs, themeFolders, loadTheme } from "./gen.ts";
import { TOKEN_NAMES, TOKENS, type TokenSpec } from "./schema.ts";
import type { FontFaceDef, ThemeDefinition } from "./theme.ts";

const none = () => undefined;
const lab = (v: string): Lab => {
  const c = parseColour(v, none);
  if (c === null) throw new Error(`no colour: ${v}`);
  return c;
};

async function defaultTheme(): Promise<ThemeDefinition> {
  const folder = themeFolders().find((f) => f.endsWith("ngfxe-theme-default"));
  if (folder === undefined) throw new Error("no default theme beside the tokens");
  return loadTheme(folder);
}

describe("colours", () => {
  it("are read as CSS reads them", () => {
    expect(toHex(lab("oklch(0.165 0 0)"))).toBe("#0e0e0e");
    expect(toHex(lab("oklch(0.99 0 0)"))).toBe("#fcfcfc");
    expect(toHex(lab("#0b62cf"))).toBe("#0b62cf");
    expect(toHex(lab("rgb(15 20 30 / 15%)"))).toBe("#0f141e");
    expect(lab("rgb(0 0 0 / 0.32)").alpha).toBeCloseTo(0.32);
    expect(lab("transparent").alpha).toBe(0);
    // a mix in OKLab, premultiplied by alpha
    const mix = lab("color-mix(in oklab, white 50%, black)");
    expect(mix.l).toBeCloseTo(0.5);
    expect(lab("color-mix(in oklab, white 9%, transparent)").alpha).toBeCloseTo(0.09);
    // another token's value, through var()
    const vars: Record<string, string> = { "--a": "var(--b)", "--b": "oklch(0.5 0 0)" };
    expect(parseColour("var(--a)", (n) => vars[n])?.l).toBeCloseTo(0.5);
    expect(parseColour("linear-gradient(red, blue)", none)).toBeNull();
    // CIE Lab and LCh, as a release build's stylesheet holds the tokens (its hex fallbacks beside them)
    expect(toHex(lab("lab(98.84% 0 0)"))).toBe("#fcfcfc");
    expect(toHex(lab("lab(4.05772% 0 0)"))).toBe("#0e0e0e");
    expect(toHex(lab("lab(42.4634% 11.5155 -65.8268)"))).toBe("#0462d3");
    expect(toHex(lab("lch(42.4634% 66.8264 279.92)"))).toBe("#0462d3");
    expect(lab("lab(50 0 0 / 40%)").alpha).toBeCloseTo(0.4);
    expect(parseColour("lch(from red l c h)", none)).toBeNull();
    // at the edges, each against its fallback in the release stylesheet: a near-black, a near-black blue, a near-white,
    // white, and its two most saturated accents
    expect(toHex(lab("lab(1.04568% -.00000745058 0)"))).toBe("#040404");
    expect(toHex(lab("lab(3.63763% -.181116 -5.28437)"))).toBe("#080d16");
    expect(toHex(lab("lab(98.26% 0 0)"))).toBe("#fafafa");
    expect(toHex(lab("lab(100% 0 0)"))).toBe("#ffffff");
    expect(toHex(lab("lab(45.6933% 66.2056 47.555)"))).toBe("#d01d21");
    expect(toHex(lab("lab(36.2048% 42.79 -66.7188)"))).toBe("#623ac3");
    // outside sRGB: each channel past its range held at 0 or 255, never wrapped
    expect(toHex(lab("lab(70% 125 -125)"))).toBe("#ff00ff");
    expect(toHex(lab("lch(70% 176.777 315)"))).toBe("#ff00ff");
    expect(toHex(lab("lab(60% 125 125)"))).toBe("#ff0000");
    expect(toHex(lab("lab(90% -125 125)"))).toBe("#00ff00");
    expect(contrast(lab("white"), lab("black"))).toBeCloseTo(21, 5);
  });

  it("are laid over their ground as a browser composites them, in gamma-encoded sRGB", () => {
    // 40 % black over white: 60 % of each channel's 255 (#999999), not linear light's (#cbcbcb)
    expect(toHex(over(lab("rgb(0 0 0 / 40%)"), lab("white")))).toBe("#999999");
    expect(toHex(over(lab("rgb(255 255 255 / 40%)"), lab("black")))).toBe("#666666");
    expect(toHex(over(lab("color-mix(in oklab, #0b62cf 75%, transparent)"), lab("white")))).toBe("#4889db");
    expect(over(lab("oklch(0.5 0 0)"), lab("white")).l).toBeCloseTo(0.5);
  });
});

describe("the contract", () => {
  it("maps every utility to its variable, no value in it", () => {
    const css = compileContract();
    expect(css).toContain("@theme inline reference {");
    expect(css).toContain("--color-card: var(--card);");
    expect(css).toContain("--text-body: var(--text-body);");
    expect(css).toContain("--text-body--line-height: var(--text-body--line-height);");
    expect(css).toContain("--spacing-control: var(--spacing-control);");
    expect(css).toContain("--spacing-chrome-top-bar: var(--chrome-top-bar);");
    // every declaration is a name for a variable
    for (const line of css.split("\n").filter((l) => /^\s+--/.test(l))) expect(line).toMatch(/: var\(--[\w-]+\);$/);
    // an app's names are in its own contract, not the kit's
    expect(css).not.toContain("--color-stage");
    // shadcn's names for the interaction fills are gone: `bg-hover`, `bg-pressed`
    expect(css).not.toContain("--color-accent");
    expect(compileContract("emulator")).toContain("--color-stage: var(--stage);");
    expect(compileContract("studio")).toContain("--color-privacy: var(--privacy);");
    expect(compileContract("catalog")).toContain("--color-catalog-picture: var(--catalog-picture);");
    expect(css).not.toContain("--color-catalog-picture");
  });

  it("names the utilities' Tailwind names", () => {
    expect(utilityName("card")).toBe("--color-card");
    expect(utilityName("chrome-panel")).toBe("--spacing-chrome-panel");
    expect(utilityName("panel-head")).toBe("--spacing-panel-head");
    expect(utilityName("spacing-form-label")).toBe("--spacing-form-label");
    expect(utilityName("text-body")).toBe("--text-body");
    expect(utilityName("scrim")).toBeNull();
  });

  it("gives the token names to the class helper and the audits", () => {
    const names = compileNames();
    expect(names).toContain('"section-title",');
    expect(names).toContain('"chrome-top-bar",');
    expect(names).not.toMatch(/"xs",/);
  });

  it("holds the chrome's sizes and the layers the shells read", () => {
    for (const n of [
      "chrome-top-bar",
      "chrome-status-bar",
      "chrome-phone-bar",
      "chrome-rail",
      "chrome-panel",
      "chrome-panel-wide",
      "chrome-inset",
      "spacing-bar-field",
      "z-base",
      "z-chrome",
      "z-popover",
      "z-overlay",
      "z-toast",
      "dur-fast",
      "dur",
      "dur-panel",
      "dur-panel-out",
      "dur-size",
      "ease-out",
      "ease-in",
      "ease-spring",
    ])
      expect(TOKEN_NAMES).toContain(n);
  });
});

describe("the themes", () => {
  it("are complete, neutral where the chrome is, readable, and their generated files are current", async () => {
    const { files, errors } = await outputs();
    expect(errors).toEqual([]);
    const { readFileSync, existsSync } = await import("node:fs");
    for (const [path, text] of files) {
      expect(existsSync(path), path).toBe(true);
      expect(readFileSync(path, "utf8"), `${path}: run npm run gen`).toBe(text);
    }
    expect(themeFolders().length).toBeGreaterThan(0);
  });

  it("are written with each app's contract beside the kit's", async () => {
    const { files } = await outputs();
    const contracts = [...files.keys()]
      .map((p) => p.replaceAll("\\", "/").split("/").pop() ?? "")
      .filter((n) => n.startsWith("contract."));
    expect(contracts.sort()).toEqual([
      "contract.catalog.css",
      "contract.css",
      "contract.emulator.css",
      "contract.studio.css",
    ]);
  });

  it("take the contract's own value for a token they leave out, and their own hue from the presets", async () => {
    const t = await defaultTheme();
    const { "font-label": _l, "label-case": _c, "icon-stroke": _s, "hue-default": _h, ...fixed } = t.fixed;
    const bare: ThemeDefinition = { ...t, fixed };
    expect(checkTheme(bare).filter((f) => f.level === "error")).toEqual([]);
    const css = compileTheme(bare, { scope: "root" });
    for (const d of ["--font-label: var(--font-mono);", "--label-case: uppercase;", "--icon-stroke: 1.5;"])
      expect(css).toContain(d);
    // the theme's own hue on the root, before every hue a page or a subtree chooses (which win over it)
    const amber = compileTheme({ ...t, fixed: { ...t.fixed, "hue-default": "amber" } }, { scope: "root" });
    const heads = [...amber.matchAll(/^(.*\[data-hue="\w+"\]) \{$/gm)].map((m) => m[1]);
    expect(heads.slice(0, 2)).toEqual([':root, [data-hue="amber"]', '[data-hue="blue"]']);
    expect(heads.filter((h) => h?.includes(":root"))).toEqual([':root, [data-hue="amber"]']);
    const none = { ...t, fixed: { ...t.fixed, "hue-default": "teal" } };
    expect(checkComplete(none).map((f) => f.text)).toContain(
      "default: --hue-default is teal, no preset (blue, violet, emerald, amber, rose, graphite)",
    );
  });

  it("give the skin editor's marks one colour each, the same in every theme, mode and hue, their roles' hues apart", async () => {
    const marks = TOKEN_NAMES.filter((n) => n.startsWith("edit-"));
    expect(marks).toEqual([
      "edit-point",
      "edit-control",
      "edit-mirror",
      "edit-guide",
      "edit-finding",
      "edit-rim-dark",
      "edit-rim-light",
      "edit-layer-key",
      "edit-layer-screen",
      "edit-layer-light",
      "edit-layer-plain",
    ]);
    for (const n of marks) {
      const s: TokenSpec = TOKENS[n];
      expect(s.axis, n).toBe("fixed");
      expect(s.default, n).toBeDefined();
    }
    // no theme gives one of its own: what a point looks like is the same under every look and accent
    for (const folder of themeFolders()) {
      const t = await loadTheme(folder);
      for (const n of marks)
        expect((t.fixed as Record<string, string | undefined>)[n], `${folder}: ${n}`).toBeUndefined();
    }
    const value = (n: (typeof marks)[number]) => lab((TOKENS[n] as TokenSpec).default ?? "");
    const hue = (n: (typeof marks)[number]) => {
      const c = value(n);
      return (Math.atan2(c.b, c.a) * 180) / Math.PI;
    };
    const apart = (x: number, y: number) => {
      const d = Math.abs(x - y) % 360;
      return Math.min(d, 360 - d);
    };
    // a handle never reads as a point, nor the mirror or a guide as either, nor a finding as a handle
    expect(apart(hue("edit-control"), hue("edit-point"))).toBeGreaterThanOrEqual(60);
    for (const [x, y] of [
      ["edit-mirror", "edit-point"],
      ["edit-mirror", "edit-control"],
      ["edit-guide", "edit-point"],
      ["edit-guide", "edit-control"],
      ["edit-guide", "edit-mirror"],
      ["edit-finding", "edit-control"],
      ["edit-finding", "edit-guide"],
    ] as const)
      expect(apart(hue(x), hue(y)), `${x} and ${y}`).toBeGreaterThanOrEqual(30);
    // the two rims: one dark, one light, far apart, so that one of them stands out on any picture
    expect(contrast(value("edit-rim-dark"), value("edit-rim-light"))).toBeGreaterThan(15);
  });

  it("gives the default theme's bars today's colours", async () => {
    expect(themeColours(await defaultTheme())).toEqual({ dark: "#0e0e0e", light: "#fafafa" });
  });

  it("each state the stage a phone shows by default, and its facts carry it", async () => {
    // Minimal, Phone lights on the RH-37 (the 3220's grip lights)
    for (const folder of themeFolders()) {
      const t = await loadTheme(folder);
      expect(checkStage(t), t.id).toEqual([]);
      expect(t.stage, t.id).toEqual({ default: "minimal", lights: ["RH-37"] });
      expect(compileMeta(t), t.id).toContain(
        'export const STAGE = { default: "minimal", lights: ["RH-37"] } as const;',
      );
    }
  });

  it("each name its fonts as the credits do, each under the SIL Open Font License 1.1, and its facts carry them", async () => {
    const names: Record<string, string[]> = {};
    for (const folder of themeFolders()) {
      const t = await loadTheme(folder);
      names[t.id] = fontNames(t);
      expect(compileMeta(t), t.id).toContain(`export const FONTS = ${JSON.stringify(fontNames(t))} as const;`);
      // the app's credits say so of every theme a build carries
      for (const face of t.fonts) expect(face.licence, `${t.id}: ${face.family}`).toBe("OFL-1.1");
    }
    expect(names.default).toEqual(["Geist", "Geist Mono"]);
    // a family once, in the theme's order, whatever its faces
    const face = (family: string): FontFaceDef => ({ family, weight: "400", files: [], licence: "", source: "" });
    expect(fontNames({ fonts: [face("B Variable"), face("A"), face("B Variable")] })).toEqual(["B", "A"]);
  });

  it("refuse a theme that states no stage default, or one it cannot have", async () => {
    const t = await defaultTheme();
    const { stage: _stage, ...rest } = t;
    expect(checkStage(rest as unknown as ThemeDefinition).map((f) => f.text)).toEqual([
      "default: states no stage default",
    ]);
    const lights = { ...t, stage: { default: "lights", lights: [] } } as unknown as ThemeDefinition;
    expect(checkStage(lights).map((f) => f.text)).toEqual([
      "default: the stage's default lights is not minimal or dynamic",
    ]);
    const twice = { ...t, stage: { default: "minimal", lights: ["RH-37", "RH-37"] } } as ThemeDefinition;
    expect(checkStage(twice).map((f) => f.text)).toEqual(["default: the stage's Phone lights products name one twice"]);
    expect(checkComplete(rest as unknown as ThemeDefinition).map((f) => f.text)).toContain(
      "default: states no stage default",
    );
  });

  it("refuse a theme with a value missing or one the contract does not name", async () => {
    const t = await defaultTheme();
    const { card: _card, ...light } = t.light;
    const broken = { ...t, light: { ...light, nonsense: "red" } } as unknown as ThemeDefinition;
    const found = checkComplete(broken).map((f) => f.text);
    expect(found).toContain("default: --card has no light value");
    expect(found).toContain("default: --nonsense is no light token of the contract");
    expect(checkTheme(broken).every((f) => f.level === "error")).toBe(true);
  });

  it("refuse colour in the chrome, say a tinted shadow, and leave the marks their colour", async () => {
    const t = await defaultTheme();
    const tinted = { ...t, dark: { ...t.dark, card: "oklch(0.2 0.03 250)", border: "var(--primary)" } };
    const found = checkNeutral(tinted).filter((f) => f.level === "error");
    expect(found.map((f) => f.text).some((x) => x.startsWith("default dark: --card has chroma"))).toBe(true);
    // a line that reads the hue is coloured under every hue
    expect(found.filter((f) => f.text.includes("--border")).length).toBe(6);
    // today's default: no error, and no note (every shadow neutral, the menu well's too)
    const notes = checkNeutral(t);
    expect(notes).toEqual([]);
  });

  it("refuse words too faint on their ground, in either mode, under any hue", async () => {
    const t = await defaultTheme();
    expect(checkContrast(t)).toEqual([]);
    const faint = { ...t, light: { ...t.light, "muted-foreground": "oklch(0.75 0 0)" } };
    expect(checkContrast(faint).map((f) => f.text)[0]).toMatch(/^default light: --muted-foreground on --background is/);
    const hue = {
      ...t,
      hues: { ...t.hues, amber: { ...t.hues.amber, dark: { fill: "oklch(0.8 0.15 75)", text: "white" } } },
    };
    expect(checkContrast(hue).map((f) => f.text)).toEqual([
      expect.stringMatching(/^default dark \(amber\): --primary-foreground on --primary is/),
      expect.stringMatching(/^default dark \(amber\): --primary-foreground on --primary-hover is/),
      expect.stringMatching(/^default dark \(amber\): --primary-foreground on --primary-pressed is/),
    ]);
  });

  it("refuse a field's edge or a chosen value's line under 3:1, the line under every hue", async () => {
    const t = await defaultTheme();
    // a field's edge at the control's hairline (1.5:1)
    const hairline = { ...t, light: { ...t.light, input: "oklch(0.86 0 0)" } };
    expect(checkContrast(hairline).map((f) => f.text)).toEqual([
      expect.stringMatching(/^default light: --input on --background is 1\.\d\d:1, under 3:1$/),
      expect.stringMatching(/^default light: --input on --card is/),
      expect.stringMatching(/^default light: --input on --popover is/),
    ]);
    // the line at its old strength (45 %: about 2:1), refused under each hue it reads
    const faint = {
      ...t,
      light: { ...t.light, "selected-border": "color-mix(in oklab, var(--primary) 45%, transparent)" },
    };
    const found = checkContrast(faint).map((f) => f.text);
    expect(found).toContain("default light: --selected-border on --card is 2.05:1, under 3:1");
    expect(found.filter((f) => f.includes("(rose): --selected-border on --card"))).toHaveLength(1);
  });

  it("hold the menu's well and the stage to the page's pairs, with the tokens each declares again", async () => {
    const t = await defaultTheme();
    // the scale's control level holds 3:1 on the well and the stage as on the page
    expect(checkContrast(t)).toEqual([]);
    // a lighter one does not: the well, the darkest light ground, finds it first
    const light = { ...t, light: { ...t.light, "faint-foreground": "oklch(0.68 0 0)" } };
    const found = checkContrast(light).map((f) => f.text);
    expect(found).toContainEqual(
      expect.stringMatching(/^default light: --menu-faint on --menu-well is 2\.\d\d:1, under 3:1$/),
    );
    // the well's own line at 70 %: under 3:1 on the well, under the blue
    const line = {
      ...t,
      light: { ...t.light, "menu-selected-border": "color-mix(in oklab, var(--primary) 70%, transparent)" },
    };
    expect(checkContrast(line).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default light: --menu-selected-border on --menu-well is 2\.\d\d:1, under 3:1$/),
    );
  });

  it("hold a chosen card in a dialog to the dialog's own fill, under every hue", async () => {
    const t = await defaultTheme();
    const dark = (share: number) => ({
      ...t,
      dark: { ...t.dark, "selected-popover": `color-mix(in oklab, var(--primary) ${String(share)}%, var(--popover))` },
    });
    expect(checkContrast(t)).toEqual([]);
    expect(checkSteps(t)).toEqual([]);
    // a card's share on the dialog's lighter fill: the secondary words too faint under three hues
    expect(checkContrast(dark(15)).map((f) => f.text)).toEqual([
      "default dark (emerald): --muted-foreground on --selected-popover is 4.46:1, under 4.5:1",
      "default dark (amber): --muted-foreground on --selected-popover is 4.42:1, under 4.5:1",
      "default dark (graphite): --muted-foreground on --selected-popover is 4.09:1, under 4.5:1",
    ]);
    // and too little of the hue: no step the eye sees over the plain card
    expect(checkSteps(dark(6)).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default dark \(rose\): --selected-popover for --popover on --popover is 1\.0\d\d:1/),
    );
  });

  it("hold every state step between its floor and its ceiling, the hue's in every hue, a held one past its hover", async () => {
    const t = await defaultTheme();
    expect(checkSteps(t)).toEqual([]);
    // a hover too faint (a dark card's old 1.10:1) and one too strong (11 %, a step that shouts)
    const faint = { ...t, dark: { ...t.dark, hover: "color-mix(in oklab, var(--foreground) 4%, transparent)" } };
    expect(checkSteps(faint).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default dark: --hover on --card is 1\.0\d\d:1, outside 1\.12 to 1\.18$/),
    );
    const loud = {
      ...t,
      light: { ...t.light, "card-hover": "color-mix(in oklab, var(--foreground) 11%, transparent)" },
    };
    expect(checkSteps(loud).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default light: --card-hover on --card is 1\.2\d\d:1, outside 1\.12 to 1\.18$/),
    );
    // the primary action's step toward the page's words: nothing at all under the graphite hue, whose fill is them
    const words = {
      ...t,
      light: { ...t.light, "primary-hover": "color-mix(in oklab, var(--primary), var(--foreground) 10%)" },
    };
    expect(checkSteps(words).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default light \(graphite\): --primary-hover for --primary on --background is 1\.0\d\d:1/),
    );
    // a held step hardly past its hover (the old dark 8 % over 6.5 %): a click under a mouse that barely shows
    const close = { ...t, dark: { ...t.dark, pressed: "color-mix(in oklab, var(--foreground) 8%, transparent)" } };
    expect(checkSteps(close).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default dark: --pressed on --background is 1\.0[0-7]\d:1 past --hover, under 1\.08$/),
    );
    // a dimmed control's words under 3:1
    const dim = { ...t, light: { ...t.light, "opacity-disabled": "0.3" } };
    expect(checkSteps(dim).map((f) => f.text)).toContainEqual(
      expect.stringMatching(/^default light: --foreground disabled \(0\.3\) on --background is 1\.9\d:1, under 3:1$/),
    );
  });
});

describe("the compiler", () => {
  it("writes every mode, density, hue and condition from the schema, on the root", async () => {
    const css = compileTheme(await defaultTheme(), { scope: "root" });
    for (const head of [
      ':root, [data-mode="light"] {',
      ':root[data-mode="dark"], [data-mode="dark"] {',
      "@media (prefers-color-scheme: dark) {",
      "@media (any-pointer: fine) and (min-width: 1024px) {",
      "@media (any-pointer: fine) and (min-width: 1024px) and (any-pointer: coarse) {",
      '[data-density="compact"] {',
      '[data-density="comfortable"] {',
      "@media (max-width: 639.98px) {",
      "@media (prefers-reduced-motion: reduce) {",
      ':root, [data-hue="blue"] {',
      '[data-hue="graphite"] {',
      "@font-face {",
    ])
      expect(css).toContain(head);
    // a swatch's own hue reads its primary again
    expect(css).toMatch(/\[data-hue\] \{\n {2}--primary: var\(--hue-light\);/);
    // every token the theme gives a value to is written
    for (const n of TOKEN_NAMES) {
      const s: TokenSpec = TOKENS[n];
      if (s.axis !== "fixed" || s.narrow === true) expect(css, n).toContain(`--${n}: `);
    }
    // a size worked out from others is written again in each density's block, so a subtree's density resolves its own
    const count = (d: string) => css.split(`  ${d}: `).length - 1;
    expect(count("--spacing-field-lead")).toBe(4);
    expect(count("--panel-head")).toBe(4);
    // and an inline link's band once more for a touch laptop
    expect(count("--spacing-hit-text")).toBe(5);
  });

  it("scopes another theme under its attribute, a step stronger than the default's", () => {
    const t = '[data-ui-theme="odd"][data-ui-theme="odd"]';
    expect(scopeSelector(":root", "odd")).toBe(`:root${t}`);
    expect(scopeSelector(':root, [data-mode="light"]', "odd")).toBe(
      `:root${t}, ${t}[data-mode="light"], ${t} [data-mode="light"]`,
    );
    expect(scopeSelector('[data-mode="dark"] [data-hue]', "odd")).toBe(
      `${t}[data-mode="dark"] [data-hue], ${t} [data-mode="dark"] [data-hue]`,
    );
  });

  it("writes a scoped theme with no selector outside its attribute", async () => {
    const css = compileTheme(await defaultTheme(), {
      scope: "scoped",
      fontUrl: (s) => `fonts/${s.split("/").pop() ?? ""}`,
    });
    const selectors = [...css.matchAll(/^[ \t]*([^@\s{/][^{\n]*)\{$/gm)].map((m) => (m[1] ?? "").trim());
    expect(selectors.length).toBeGreaterThan(10);
    for (const sel of selectors) for (const part of sel.split(",")) expect(part).toContain('[data-ui-theme="default"]');
    expect(css).toContain('src: url("fonts/geist-latin-wght-normal.woff2")');
  });
});
