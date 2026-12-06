// SPDX-License-Identifier: MPL-2.0
// What the page keeps in this browser's storage (`@ngfxe/ui-kit/storage`): the view's preferences and the panes' sizes.

import { pageStorage, type KeyStore } from "@ngfxe/ui-kit/storage";

/** What the page keeps in the browser's storage. */
export type Prefs = Pick<KeyStore, "get" | "set">;

/** The page's storage: a browser that refuses it keeps nothing. */
export const browserPrefs: Prefs = pageStorage;

/** A pane's size, read from the browser's storage (`key`) within its bounds. */
export function keptSize(key: string, fallback: number, min: number, max: number): number {
  const v = Number(browserPrefs.get(key) ?? "NaN");
  return Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;
}
