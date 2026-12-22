// SPDX-License-Identifier: MPL-2.0
// The families of models with web modules of their own that the page offers (`@ngfxe/core`'s FAMILIES): in a browser
// each whose Release flag is on (`models.early` for the released ones, `models.next` for one still being made), with its
// own machine and factory modules; over a host's own core (the desktop app's, the Android app's) none apart (it lists
// the models its build has). The family whose module the page's core runs is kept per browser, so a page whose storage
// holds such a phone starts that module at once; one that holds none starts today's.

import { familiesOffered, isFamily } from "@ngfxe/core";
import { pageStorage } from "@ngfxe/ui-kit/storage";

import { flagOn, type Flags } from "./flags";

/** Where the page keeps the family its core runs the module of (empty: today's modules): per browser, never in a
 *  phone's options. */
export const FAMILY_KEY = "ngfxe.family";

/** The families the page offers apart: every one whose flag is on; none over a host's own core (`native`). */
export function offeredFamilies(flags: Flags, native: boolean): string[] {
  return native ? [] : familiesOffered((key) => flagOn(flags, key)).map((f) => f.name);
}

/** The family whose module the page starts with: the one kept in this browser, where the page offers it. */
export function storedFamily(offered: readonly string[]): string | null {
  const f = pageStorage.get(FAMILY_KEY);
  return f !== null && isFamily(f) && offered.includes(f) ? f : null;
}
