// SPDX-License-Identifier: MPL-2.0
// The appearance shared by every page of the origin (the colour mode, the hue and the density): the app and the firmware studio read and write the same storage keys, so a choice made in one
// holds in the other. This module holds the choices, their names, the keys, and reading and applying them; it imports
// no store, since each page has its own, and `ThemeProvider` applies it.

import { HUES } from "@ngfxe/ui-tokens/names";
import { UI_THEME_KEY } from "@ngfxe/ui-tokens/keys";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";
import { LEGACY_MODE_KEY, MODE_KEY, MODES, type Mode } from "./theme-keys";

/** The colour modes (dark the default) and the keys the mode is kept under: `./theme-keys.ts`'s, which the access
 *  link's page reads alone. */
export { LEGACY_MODE_KEY, MODE_KEY, MODES, type Mode };

/** The hue presets: the accent's colour (the primary action, focus, the selection; nothing else). */
export { HUES };
export type Hue = (typeof HUES)[number];

/** The density: the page's own (decided by the pointer and the window, in CSS) or one chosen for this device. */
export const DENSITIES = ["auto", "compact", "comfortable"] as const;
export type DensityChoice = (typeof DENSITIES)[number];

/** The theme every build has: the release build's only one. */
export const DEFAULT_THEME = "default";

/** The modes' names, as a menu lists them. */
export const MODE_WORDS: Record<Mode, string> = { dark: "Dark", light: "Light", system: "System" };

/** The presets' names (each item's swatch is the preset's own primary, in the mode in use). */
export const HUE_WORDS: Record<Hue, string> = {
  blue: "Blue",
  violet: "Violet",
  emerald: "Emerald",
  amber: "Amber",
  rose: "Rose",
  graphite: "Graphite",
};

/** The densities' names. */
export const DENSITY_WORDS: Record<DensityChoice, string> = {
  auto: "Auto",
  compact: "Compact",
  comfortable: "Comfortable",
};

/** The storage keys of the other choices; the theme's is the tokens' (the development build's loader reads it before
 *  the page starts). */
export const HUE_KEY = "ngfxe.hue";
export const DENSITY_KEY = "ngfxe.density";
export { UI_THEME_KEY };

/** The key the hue was kept under before it had its own name (`accent`): read when the new key holds none. */
export const LEGACY_HUE_KEY = "ngfxe.accent";

/** What a page shows: the choices (`hue` null: none chosen, the theme's own). */
export interface Appearance {
  mode: Mode;
  hue: Hue | null;
  density: DensityChoice;
  theme: string;
}

const isMode = (v: string | null): v is Mode => (MODES as readonly (string | null)[]).includes(v);
const isHue = (v: string | null): v is Hue => (HUES as readonly (string | null)[]).includes(v);
const isDensity = (v: string | null): v is DensityChoice => (DENSITIES as readonly (string | null)[]).includes(v);

/** A choice kept under `key`, else under its old key `legacy` (then kept under `key` too, given `put`), else none. */
function kept<T extends string>(
  get: (key: string) => string | null,
  put: ((key: string, value: string) => void) | undefined,
  key: string,
  legacy: string | null,
  is: (v: string | null) => v is T,
): T | null {
  const own = get(key);
  if (is(own)) return own;
  if (legacy === null) return null;
  const old = get(legacy);
  if (!is(old)) return null;
  put?.(key, old);
  return old;
}

/**
 * The choices a browser kept (`get`: its storage, by key), else dark, the theme's own hue (null), the device's density
 * and the default theme. A mode or hue found only under its old key is read from there and, given `put`, kept under the
 * new key from then on.
 */
export function readAppearance(
  get: (key: string) => string | null,
  put?: (key: string, value: string) => void,
): Appearance {
  const mode = kept(get, put, MODE_KEY, LEGACY_MODE_KEY, isMode);
  const hue = kept(get, put, HUE_KEY, LEGACY_HUE_KEY, isHue);
  const density = kept(get, put, DENSITY_KEY, null, isDensity);
  const theme = get(UI_THEME_KEY);
  return {
    mode: mode ?? "dark",
    hue,
    density: density ?? "auto",
    theme: theme !== null && /^[a-z][a-z0-9-]*$/.test(theme) ? theme : DEFAULT_THEME,
  };
}

/** Applies choices: the theme's stylesheet reads `data-mode`, `data-hue` and `data-density` on the root (none for the
 *  theme's own hue or the device's own density). `ThemeProvider` sets the theme's attribute once its stylesheet has
 *  loaded. */
export function applyAppearance(
  choice: { mode?: Mode; hue?: Hue | null; density?: DensityChoice },
  root: HTMLElement = document.documentElement,
): void {
  if (choice.mode !== undefined) root.dataset.mode = choice.mode;
  if (choice.hue === null) delete root.dataset.hue;
  else if (choice.hue !== undefined) root.dataset.hue = choice.hue;
  if (choice.density !== undefined) {
    if (choice.density === "auto") delete root.dataset.density;
    else root.dataset.density = choice.density;
  }
}

/** A hue preset's id, or null. */
export function asHue(v: string | null | undefined): Hue | null {
  return (HUES as readonly (string | null | undefined)[]).includes(v) ? (v as Hue) : null;
}

/** A theme a development build can show: its id, its name, its default stage (`@ngfxe/ui-tokens`' `ThemeStage`) and
 *  its fonts' names for the credits (`fontNames`, from the build's loader). */
export interface ThemeEntry {
  id: string;
  name: string;
  stage: ThemeStage;
  fonts?: readonly string[];
}

/**
 * The development build's themes, registered before the page's script runs by the build's theme loader
 * (`themes/loader.js`); none in a release build, whose one theme is in its stylesheet. `load` fetches a theme's
 * stylesheet and fonts once and resolves when they apply.
 */
export interface ThemeRegistry {
  readonly themes: readonly ThemeEntry[];
  load(id: string): Promise<void>;
}

/** The hook the loader registers through (the same name in every build). */
export const REGISTRY_HOOK = "__ngfxeThemes";

/** The development build's themes, or null (a release build). */
export function themeRegistry(): ThemeRegistry | null {
  const r = (globalThis as Record<string, unknown>)[REGISTRY_HOOK];
  if (typeof r !== "object" || r === null) return null;
  const reg = r as Partial<ThemeRegistry>;
  return Array.isArray(reg.themes) && typeof reg.load === "function" ? (reg as ThemeRegistry) : null;
}
