// SPDX-License-Identifier: MPL-2.0
// The drawn phone's corners, the theme's: its `--drawn-corner` over the default theme's (0.5 rem, the base radius the
// geometry's `CORNER` is drawn for): 1 in the default, 0 square, 3 for a theme three times as round. The presenter lays
// the phone out with it (`../PhoneView.tsx`), so its keys' shapes, drawn and hit alike, follow the theme.

import { useSyncExternalStore } from "react";

import { onTokens, tokenPx } from "@ngfxe/ui-kit/tokens";

/** The default theme's base radius, rem: what the geometry's corners are drawn for. */
export const BASE_CORNER_REM = 0.5;

/** The theme's corners over the default's, from a CSS pixel length and the page's rem; 1 where the page cannot say. */
export function cornerScale(px: number, remPx: number): number {
  if (!Number.isFinite(px) || px < 0 || !(remPx > 0)) return 1;
  return px / (BASE_CORNER_REM * remPx);
}

/** The page's rem in CSS pixels (16 where it cannot say). */
function rem(): number {
  const v = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
  return v > 0 ? v : 16;
}

/** The theme's corners as the page has them now. */
export function drawnCorner(): number {
  return cornerScale(tokenPx("--drawn-corner"), rem());
}

/** The theme's corners, read again when the theme, mode or a condition changes the tokens. */
export function useDrawnCorner(): number {
  return useSyncExternalStore(onTokens, drawnCorner, () => 1);
}
