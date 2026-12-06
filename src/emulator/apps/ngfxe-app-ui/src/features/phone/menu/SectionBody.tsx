// SPDX-License-Identifier: MPL-2.0
// A section's body with the running phone (`../registry/sections.ts` names each). Only the section shown renders, so a
// collapsed menu or another section costs nothing per status report. Every button is a command the menus already have.

import { useApp } from "../../../store/context";
import { type MenuSection } from "../../../store/store";
import { sectionOf } from "../registry/sections";

/** A section's body: it follows every report, and only the open section has one. */
export function SectionBody({ section }: { section: MenuSection }) {
  const phone = useApp((s) => s.phone);
  const { Body } = sectionOf(section);
  return phone ? <Body phone={phone} /> : null;
}
