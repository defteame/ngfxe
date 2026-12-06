// SPDX-License-Identifier: MPL-2.0
// How the page is laid out, the app's rules from the kit's layout model (`@ngfxe/ui-kit/layout`) and the window's
// width; the one place a part may ask (`./ShellProvider.tsx` keeps it current):
//
// - **the shell**: the phone's on a phone-shaped window; the tablet's under a finger alone (no fine pointer, none that
//   hovers); else the desktop's;
// - **the facets** dock as a column from 1024 px wide, **the side panel** from 1280 px, except in the phone's shell;
//   narrower, each is a sheet over the page.

import type { Layout } from "@ngfxe/ui-kit/layout";

export type Shell = "desktop" | "tablet" | "phone";

/** Beside the page, or a sheet over it. */
export type Place = "dock" | "sheet";

/** The least window width, CSS pixels, at which each docks. */
export const DOCK = { facets: 1024, panel: 1280 } as const;

export interface ShellLayout {
  shell: Shell;
  facets: Place;
  panel: Place;
  /** The primary pointer is a finger's: targets 44 px. */
  finger: boolean;
}

/** The shell a layout asks for (module head). */
export function shellOf(l: Pick<Layout, "viewport" | "pointer">): Shell {
  if (l.viewport === "phone") return "phone";
  return l.pointer.coarse && !l.pointer.fine && !l.pointer.hover ? "tablet" : "desktop";
}

/** The page's layout in a window `width` wide; `shell`, the one drawn where a change waits. */
export function shellLayout(l: Layout, width: number, shell: Shell = shellOf(l)): ShellLayout {
  const docks = (from: number): Place => (shell !== "phone" && width >= from ? "dock" : "sheet");
  return { shell, facets: docks(DOCK.facets), panel: docks(DOCK.panel), finger: l.pointer.coarse };
}
