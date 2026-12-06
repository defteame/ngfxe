// SPDX-License-Identifier: MPL-2.0
// Applies the appearance (`./theme.ts`'s choices): `<html>`'s attributes (`data-mode`, `data-hue`, `data-density`, and
// in a development build `data-ui-theme` once that theme's stylesheet has arrived), the browser bars' colour
// (`<meta name="theme-color">`: the theme's `--background` in the mode shown, in sRGB), and the choices kept per
// device. The mode and hue may live in a page's store (`mode`, `onMode`, `hue`, `onHue`, where the commands and the
// palette read them) or in the provider; the density and theme are the provider's. A hue never chosen is the theme's
// own (`--hue-default`: no `data-hue`). `useTheme()` gives the appearance controls all of it. A density chosen (not the
// device's own) is the layout model's too (`./layout.ts`), so the shells lay the page out for it, not for the window.

import { parseColour, toHex } from "@ngfxe/ui-tokens/color";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import {
  applyAppearance,
  asHue,
  DEFAULT_THEME,
  DENSITY_KEY,
  HUE_KEY,
  HUES,
  MODE_KEY,
  readAppearance,
  themeRegistry,
  UI_THEME_KEY,
  type DensityChoice,
  type Hue,
  type Mode,
  type ThemeEntry,
} from "./theme";
import { LayoutProvider, type LayoutPart } from "./layout";
import { pageStorage, type KeyStore } from "./storage";
import { invalidateTokens, onTokens, readToken } from "./tokens";

/** Where the provider keeps the choices. */
export type ThemeStorage = Pick<KeyStore, "get" | "set">;

/** What `useTheme()` gives. */
export interface ThemeState {
  mode: Mode;
  /** The hue that shows: the one chosen, else the theme's own. */
  hue: Hue;
  /** Whether the person chose it (else it is the theme's own). */
  hueChosen: boolean;
  density: DensityChoice;
  /** The theme shown (`default` in a release build). */
  theme: string;
  /** The themes the build has, for a selector: none in a release build (its one theme is no choice). */
  themes: readonly ThemeEntry[];
  setMode(m: Mode): void;
  setHue(h: Hue): void;
  setDensity(d: DensityChoice): void;
  setTheme(id: string): void;
}

const Context = createContext<ThemeState | null>(null);

/** The appearance, from the nearest `ThemeProvider`. */
export function useTheme(): ThemeState {
  const s = useContext(Context);
  if (s === null) throw new Error("useTheme() outside a ThemeProvider");
  return s;
}

/** `useTheme()` where a page may draw a part of itself outside the provider (a test's part alone): null there. */
export function useOptionalTheme(): ThemeState | null {
  return useContext(Context);
}

/** The browser bars' colour: the theme's current `--background` in sRGB; null without a stylesheet to read. */
export function barColour(): string | null {
  const bg = readToken("--background");
  if (bg === "") return null;
  const c = parseColour(bg, (n) => readToken(n as `--${string}`) || undefined);
  return c === null ? null : toHex(c);
}

/** The theme's own hue (`--hue-default`), as the page has it: the first preset where it says none. */
export function themeOwnHue(): Hue {
  return asHue(readToken("--hue-default")) ?? HUES[0];
}

/** Puts the bars' colour on the page's `<meta name="theme-color">`, if it has one. */
function putBarColour(): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  const c = barColour();
  if (meta !== null && c !== null && meta.content !== c) meta.content = c;
}

export function ThemeProvider({
  children,
  mode: modeProp,
  hue: hueProp,
  onMode,
  onHue,
  storage = pageStorage,
  root,
}: {
  children: ReactNode;
  /** The mode as the page's store keeps it (with `onMode`); left out, the provider keeps it. */
  mode?: Mode;
  onMode?: (m: Mode) => void;
  /** The hue as the page's store keeps it (with `onHue`; null: none chosen, the theme's own); left out, the provider
   *  keeps it. */
  hue?: Hue | null;
  onHue?: (h: Hue) => void;
  /** Where the provider's own choices are kept (the page's storage). */
  storage?: ThemeStorage;
  /** The element the attributes go on (the document's root). */
  root?: HTMLElement;
}) {
  const [kept] = useState(() => readAppearance((k) => storage.get(k)));
  const [ownMode, setOwnMode] = useState<Mode>(kept.mode);
  const [ownHue, setOwnHue] = useState<Hue | null>(kept.hue);
  const [density, setDensityState] = useState<DensityChoice>(kept.density);
  const [theme, setThemeState] = useState<string>(kept.theme);
  const registry = themeRegistry();
  const themes = useMemo(() => registry?.themes ?? [], [registry]);
  const mode = modeProp ?? ownMode;
  // a kept theme this build lacks (removed since, or another build's): the default shows and is reported as shown;
  // the kept value is left alone for the person's next choice to overwrite
  const shown = theme === DEFAULT_THEME || themes.some((t) => t.id === theme) ? theme : DEFAULT_THEME;
  const chosen = hueProp !== undefined ? hueProp : ownHue;
  // the theme's own hue, read again whenever its stylesheet, the mode or a condition changes the tokens
  const themeHue = useSyncExternalStore(onTokens, themeOwnHue, () => HUES[0]);
  const hue = chosen ?? themeHue;

  useEffect(() => {
    applyAppearance({ mode, hue: chosen, density }, root);
    invalidateTokens();
    putBarColour();
  }, [mode, chosen, density, root]);

  // the theme: its stylesheet loaded (a development build's registry), then its attribute; the default's is the page's
  // own stylesheet, so none
  useEffect(() => {
    const el = root ?? document.documentElement;
    if (shown === DEFAULT_THEME || registry === null) {
      el.removeAttribute("data-ui-theme");
      invalidateTokens();
      putBarColour();
      return;
    }
    let live = true;
    registry
      .load(shown)
      .then(() => {
        if (!live) return;
        el.setAttribute("data-ui-theme", shown);
        invalidateTokens();
        putBarColour();
      })
      .catch(() => {
        if (live) el.removeAttribute("data-ui-theme");
      });
    return () => {
      live = false;
    };
  }, [shown, registry, root]);

  // the system's mode changes what shows under `system`, and a stylesheet that arrives changes a value
  useEffect(() => {
    const media = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
    media?.addEventListener("change", putBarColour);
    const off = onTokens(putBarColour);
    return () => {
      media?.removeEventListener("change", putBarColour);
      off();
    };
  }, []);

  const setMode = useCallback(
    (m: Mode) => {
      if (onMode !== undefined) onMode(m);
      else {
        storage.set(MODE_KEY, m);
        setOwnMode(m);
      }
    },
    [onMode, storage],
  );
  const setHue = useCallback(
    (h: Hue) => {
      if (onHue !== undefined) onHue(h);
      else {
        storage.set(HUE_KEY, h);
        setOwnHue(h);
      }
    },
    [onHue, storage],
  );
  const setDensity = useCallback(
    (d: DensityChoice) => {
      storage.set(DENSITY_KEY, d);
      setDensityState(d);
    },
    [storage],
  );
  const setTheme = useCallback(
    (id: string) => {
      storage.set(UI_THEME_KEY, id);
      setThemeState(id);
    },
    [storage],
  );

  const value = useMemo<ThemeState>(
    () => ({
      mode,
      hue,
      hueChosen: chosen !== null,
      density,
      theme: shown,
      themes,
      setMode,
      setHue,
      setDensity,
      setTheme,
    }),
    [mode, hue, chosen, density, shown, themes, setMode, setHue, setDensity, setTheme],
  );
  // always the one provider, a part or none, so a change of density keeps the page mounted
  const layout = useMemo<LayoutPart>(() => (density === "auto" ? {} : { density }), [density]);
  return (
    <Context.Provider value={value}>
      <LayoutProvider layout={layout}>{children}</LayoutProvider>
    </Context.Provider>
  );
}
