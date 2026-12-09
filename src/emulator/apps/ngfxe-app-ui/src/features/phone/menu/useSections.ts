// SPDX-License-Identifier: MPL-2.0
// The sections of the menu as it stands, and the one it shows: the registry's `sectionsShown`, by the developer options'
// switch and whether the running phone's files can be read.

import { runningFiles } from "../../../store/can";
import { useApp } from "../../../store/context";
import type { MenuSection } from "../../../store/store";
import { useDeveloper } from "../../developer";
import { type Section, sectionsShown } from "../registry/sections";

/** The sections of the menu as it stands. */
export function useSections(): readonly Section[] {
  return sectionsShown(useDeveloper(), useApp(runningFiles));
}

/** The section the menu shows: the one kept, or Actions where none is or this phone's menu has it not. */
export function useSectionShown(): MenuSection {
  const sections = useSections();
  const kept = useApp((s) => s.menu.section);
  return sections.find((s) => s.id === kept)?.id ?? "actions";
}
