// SPDX-License-Identifier: MPL-2.0
// The sections of the menu as it stands (the registry's `sectionsShown`, by the one switch: useDeveloper).

import { useDeveloper } from "../../developer";
import { type Section, sectionsShown } from "../registry/sections";

/** The sections of the menu as it stands (`sectionsShown`, by the one switch: `useDeveloper`). */
export function useSections(): readonly Section[] {
  return sectionsShown(useDeveloper());
}
