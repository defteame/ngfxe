// SPDX-License-Identifier: MPL-2.0
// The families of models with web modules of their own that the page offers (`@ngfxe/core`'s FAMILIES): in a browser
// where the Release flag `models.early` is on, each with its own machine and factory modules; on the desktop none apart
// (its core lists the models its build has). The family whose module the page's core runs is kept per browser, so a page
// whose storage holds such a phone starts that module at once; one that holds none starts today's.

import { FAMILIES, isFamily } from "@ngfxe/core";
import { pageStorage } from "@ngfxe/ui-kit/storage";

import { flagOn, type Flags } from "./flags";

/** Where the page keeps the family its core runs the module of (empty: today's modules): per browser, never in a
 *  phone's options. */
export const FAMILY_KEY = "ngfxe.family";

/** The families the page offers apart: every one where the flag is on in a browser; none on the desktop. */
export function offeredFamilies(flags: Flags, desktop: boolean): string[] {
  return !desktop && flagOn(flags, "models.early") ? FAMILIES.map((f) => f.name) : [];
}

/** The family whose module the page starts with: the one kept in this browser, where the page offers it. */
export function storedFamily(offered: readonly string[]): string | null {
  const f = pageStorage.get(FAMILY_KEY);
  return f !== null && isFamily(f) && offered.includes(f) ? f : null;
}
