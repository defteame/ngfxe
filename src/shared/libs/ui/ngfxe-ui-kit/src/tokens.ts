// SPDX-License-Identifier: MPL-2.0
// The theme's values for code that needs a number (a bar's height, a toast's width, a duration for an animation the
// page drives): code never copies a value, it reads it here. A value is the root's computed custom property, cached
// until the theme, mode, hue or density changes (`<html>`'s attributes), a media condition the theme's CSS reads
// changes, or a theme's stylesheet arrives (`invalidateTokens`). Lengths are measured in pixels by the page itself
// (`tokenPx`), whatever unit the theme wrote.

import { CONDITIONS } from "@ngfxe/ui-tokens/names";

/** The attributes of the root a token's value depends on. */
const ATTRIBUTES = ["data-ui-theme", "data-mode", "data-hue", "data-density"];

const values = new Map<string, string>();
const pixels = new Map<string, number>();
const listeners = new Set<() => void>();
let watching = false;
let probe: HTMLElement | null = null;

/** Forgets every value read, and tells whoever listens (`onTokens`): a theme's stylesheet arrived, or a test changed
 *  the page under them. */
export function invalidateTokens(): void {
  values.clear();
  pixels.clear();
  for (const l of [...listeners]) l();
}

function watch(): void {
  if (watching || typeof document === "undefined") return;
  watching = true;
  new MutationObserver(invalidateTokens).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ATTRIBUTES,
  });
  if (typeof window.matchMedia === "function")
    for (const q of Object.values(CONDITIONS)) window.matchMedia(q).addEventListener("change", invalidateTokens);
}

/** A token's value at the root (`name`: its variable, `--chrome-top-bar`), as the theme wrote it (`3rem`), or "". */
export function readToken(name: `--${string}`): string {
  watch();
  let v = values.get(name);
  if (v === undefined) {
    v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    values.set(name, v);
  }
  return v;
}

/** Several tokens' values at once, by name. */
export function readTokens<const T extends readonly `--${string}`[]>(names: T): Record<T[number], string> {
  const out = {} as Record<T[number], string>;
  for (const n of names) out[n as T[number]] = readToken(n);
  return out;
}

/** A length token in CSS pixels, as the page lays it out (NaN where it is no length). */
export function tokenPx(name: `--${string}`): number {
  watch();
  const kept = pixels.get(name);
  if (kept !== undefined) return kept;
  if (!probe?.isConnected) {
    probe = document.createElement("div");
    probe.setAttribute("aria-hidden", "true");
    probe.style.cssText = "position:absolute;visibility:hidden;pointer-events:none;top:0;left:0;height:0;";
    document.documentElement.append(probe);
  }
  probe.style.width = "";
  probe.style.width = `var(${name})`;
  // the width it is laid out at, whichever way the page lies in the window
  const px = probe.style.width === "" ? Number.NaN : parseFloat(getComputedStyle(probe).width);
  // a value the page cannot lay out yet (happy-dom, no stylesheet) is read from its text: px, or rem at 16 px
  const v = px > 0 || readToken(name) === "0px" ? px : parseLength(readToken(name));
  pixels.set(name, v);
  return v;
}

/** A plain length's pixels: `12px`, `0.75rem` (at 16 px a rem), `0`; NaN for anything else. */
export function parseLength(v: string): number {
  const m = /^(-?[\d.]+)(px|rem)?$/.exec(v.trim());
  if (!m) return Number.NaN;
  const n = Number(m[1]);
  return m[2] === "rem" ? n * 16 : n;
}

/** A duration token in milliseconds (`200ms`, `0.2s`; 0 under reduced motion, as the theme writes it). */
export function tokenMs(name: `--${string}`): number {
  const v = readToken(name);
  const m = /^(-?[\d.]+)(ms|s)$/.exec(v);
  if (!m) return Number.NaN;
  return Number(m[1]) * (m[2] === "s" ? 1000 : 1);
}

/** Called whenever the values may have changed; returns its removal. */
export function onTokens(listener: () => void): () => void {
  watch();
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
