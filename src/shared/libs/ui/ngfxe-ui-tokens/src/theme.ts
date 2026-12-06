// SPDX-License-Identifier: MPL-2.0
// A theme as its package writes it (`@ngfxe/theme-<id>`): a value for every token of the contract (`./schema.ts`) on
// each of its axes, the hue presets in both modes, and the fonts' faces with their licences. A value is CSS: a literal,
// or another token by `var()`, resolved where the page uses it.

import {
  TOKEN_NAMES,
  TOKENS,
  type DefaultedToken,
  type DensityToken,
  type FixedToken,
  type HueId,
  type ModeToken,
  type NarrowToken,
  type ReducedToken,
  type TokenSpec,
  type TouchToken,
} from "./schema.ts";

/** A theme's values for the tokens of one axis: every one, but those the contract gives a value of its own. */
export type Values<T extends string> = Readonly<
  Record<Exclude<T, DefaultedToken>, string> & Partial<Record<Extract<T, DefaultedToken>, string>>
>;

/** One file of a face (a unicode range of it), as `@font-face` takes it. */
export interface FontFile {
  /** The file as the page's build resolves it: a package's path (`@fontsource-variable/geist/files/…`). */
  readonly src: string;
  readonly format: "woff2" | "woff2-variations";
  readonly unicodeRange?: string;
}

/** A face the theme ships. */
export interface FontFaceDef {
  readonly family: string;
  /** A weight or a variable face's range (`"100 900"`). */
  readonly weight: string;
  readonly style?: "normal";
  readonly display?: "swap" | "optional" | "fallback";
  readonly files: readonly FontFile[];
  /** Its licence (an SPDX id: OFL-1.1, …) and where it comes from, for the notices. */
  readonly licence: string;
  readonly source: string;
}

/** A hue preset's colour and its words on it, in each mode. */
export interface HueValues {
  readonly light: { readonly fill: string; readonly text: string };
  readonly dark: { readonly fill: string; readonly text: string };
}

/** The stage settings a theme can make a phone's default (the app's Minimal and Screen light: its `minimal` and
 *  `dynamic`; Phone lights, `lights`, is a product's default alone — where its face has lights that signal). */
export type StageDefault = "minimal" | "dynamic";

/** The stage a phone shows in this theme where the person chose none: `default` for every phone but the products in
 *  `lights` (by type designator, `RH-37`), which show Phone lights where their face has lights that signal, else
 *  Minimal. A fact of the theme, not of its stylesheet: the app reads it from `generated/meta.ts`'s `STAGE` (in a
 *  development build, the running theme's registry entry). */
export interface ThemeStage {
  readonly default: StageDefault;
  readonly lights: readonly string[];
}

/** A theme: its name, its fonts, its stage's default and every token's values. */
export interface ThemeDefinition {
  /** Its id: the package's `@ngfxe/theme-<id>`, `data-ui-theme`'s value. */
  readonly id: string;
  /** Its name, as the theme selector shows it. */
  readonly name: string;
  /** What it looks like, in a line. */
  readonly description: string;
  /** The stage a phone shows by default in it ([`ThemeStage`]). */
  readonly stage: ThemeStage;
  readonly fonts: readonly FontFaceDef[];
  /** The colour roles, the elevation and the apps' colours: light and dark. */
  readonly light: Values<ModeToken>;
  readonly dark: Values<ModeToken>;
  /** The controls' type and sizes: comfortable (a finger, a narrow window) and compact (a fine pointer, 1024 px+). */
  readonly comfortable: Values<DensityToken>;
  readonly compact: Values<DensityToken>;
  /** Compact where a finger can touch too (a touch laptop). */
  readonly touch: Readonly<Record<TouchToken, string>>;
  /** Everything else: one value. */
  readonly fixed: Values<FixedToken>;
  /** A window under 640 px wide: the pages' pad and pictures (any of them). */
  readonly narrow: Readonly<Partial<Record<NarrowToken, string>>>;
  /** Under reduced motion. */
  readonly reduced: Readonly<Record<ReducedToken, string>>;
  /** The hue presets (its own, where the person chose none, its `--hue-default`). */
  readonly hues: Readonly<Record<HueId, HueValues>>;
}

/** A theme's maps with the contract's defaults filled in where the theme gave none (what the compiler writes and the
 *  checks judge). */
export function withDefaults(theme: ThemeDefinition): ThemeDefinition {
  const fill = <M extends object>(map: M, axis: TokenSpec["axis"]): M => {
    const out: Record<string, string> = { ...(map as Record<string, string>) };
    for (const n of TOKEN_NAMES) {
      const s: TokenSpec = TOKENS[n];
      if (s.axis === axis && s.default !== undefined && out[n] === undefined) out[n] = s.default;
    }
    return out as M;
  };
  return {
    ...theme,
    light: fill(theme.light, "mode"),
    dark: fill(theme.dark, "mode"),
    comfortable: fill(theme.comfortable, "density"),
    compact: fill(theme.compact, "density"),
    fixed: fill(theme.fixed, "fixed"),
  };
}

/** A theme, typed against the contract (an identity function). */
export function defineTheme(theme: ThemeDefinition): ThemeDefinition {
  return theme;
}
