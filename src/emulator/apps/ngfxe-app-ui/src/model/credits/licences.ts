// SPDX-License-Identifier: MPL-2.0
// A licence's page, which a Creative Commons licence asks to be linked beside the credit: those the skin format knows
// (`ngfxe_skin::v5::licence_page`, generated).

import { SKIN5 } from "@ngfxe/core";

const PAGES: ReadonlyMap<string, string> = new Map(Object.entries(SKIN5.licencePages));

/** The page of a licence by its SPDX identifier; null where the format knows none. */
export function licencePage(licence: string): string | null {
  return PAGES.get(licence) ?? null;
}
