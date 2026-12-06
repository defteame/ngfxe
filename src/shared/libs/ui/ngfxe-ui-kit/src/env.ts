// SPDX-License-Identifier: MPL-2.0
// The env adapter: what the device and the browser can do, beside the layout (`./layout.ts`). The one place a page asks
// these of the media, so no feature, store or core module branches on them:
//
// - display mode: a browser tab, or an installed app (`standalone`, `fullscreen`; iOS's home-screen app says so by
//   `navigator.standalone`);
// - reduced motion (`prefers-reduced-motion: reduce`);
// - a touch screen (`any-pointer: coarse`: haptics, a tap's tick) and a finger alone (the primary pointer coarse, none
//   that hovers, no fine one: a phone, a tablet without a mouse), and whether focusing a field unasked would bring up
//   the on-screen keyboard (no fine pointer at all).
//
// Each answer is read from a given window (a test's) or the page's; without `matchMedia` it answers as a desktop
// browser tab.

/** What the adapter reads of a window. */
export interface MediaHost {
  matchMedia(query: string): MediaQueryList;
  readonly navigator?: Navigator;
}

/** How the page is shown: in the browser's tab, or as an installed app. */
export type DisplayMode = "browser" | "standalone" | "fullscreen";

/** The media queries behind each answer. */
export const ENV_QUERIES = {
  standalone: "(display-mode: standalone)",
  fullscreen: "(display-mode: fullscreen)",
  reducedMotion: "(prefers-reduced-motion: reduce)",
  touchScreen: "(any-pointer: coarse)",
  fingerOnly: "(pointer: coarse) and (hover: none)",
  fine: "(any-pointer: fine)",
} as const;

function host(given?: MediaHost | null): MediaHost | null {
  if (given) return typeof given.matchMedia === "function" ? given : null;
  return typeof window !== "undefined" && typeof window.matchMedia === "function" ? window : null;
}

function asks(q: string, given?: MediaHost | null): boolean {
  const h = host(given);
  if (h === null) return false;
  try {
    return h.matchMedia(q).matches;
  } catch {
    // no media queries: not known
    return false;
  }
}

/** How the page is shown now (iOS's home-screen app: `standalone`). */
export function displayMode(given?: MediaHost | null): DisplayMode {
  const h = host(given);
  const nav = h?.navigator as (Navigator & { standalone?: boolean }) | undefined;
  if (nav?.standalone === true) return "standalone";
  if (asks(ENV_QUERIES.fullscreen, h)) return "fullscreen";
  return asks(ENV_QUERIES.standalone, h) ? "standalone" : "browser";
}

/** Tells `f` each time the display mode may have changed (the page installed, opened from the home screen); answers
 *  its removal. */
export function onDisplayMode(f: () => void, given?: MediaHost | null): () => void {
  const h = host(given);
  if (h === null) return () => undefined;
  const lists = [ENV_QUERIES.standalone, ENV_QUERIES.fullscreen].map((q) => h.matchMedia(q));
  for (const m of lists) m.addEventListener("change", f);
  return () => {
    for (const m of lists) m.removeEventListener("change", f);
  };
}

/** The reduced-motion query itself, to follow its changes; null where the page cannot ask. */
export function reducedMotionQuery(given?: MediaHost | null): MediaQueryList | null {
  const h = host(given);
  return h === null ? null : h.matchMedia(ENV_QUERIES.reducedMotion);
}

/** Whether less motion is asked for now. */
export function reducedMotion(given?: MediaHost | null): boolean {
  return asks(ENV_QUERIES.reducedMotion, given);
}

/** Whether the device has a touch screen (any of its pointers coarse): what a tick or a buzz can be felt on. */
export function touchScreen(given?: MediaHost | null): boolean {
  return asks(ENV_QUERIES.touchScreen, given);
}

/** Whether the page has a finger alone: its primary pointer coarse, none that hovers, no fine one. */
export function fingerOnly(given?: MediaHost | null): boolean {
  return asks(ENV_QUERIES.fingerOnly, given) && !asks(ENV_QUERIES.fine, given);
}

/** Whether focusing a field unasked would bring up the on-screen keyboard: no fine pointer at all (no mouse, touchpad
 *  or pen); false without media. */
export function softKeyboard(given?: MediaHost | null): boolean {
  return host(given) !== null && !asks(ENV_QUERIES.fine, given);
}
