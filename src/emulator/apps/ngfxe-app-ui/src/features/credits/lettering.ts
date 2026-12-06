// SPDX-License-Identifier: MPL-2.0
// The credits' words on the text's fonts: the one theme's, as its facts name them (`@ngfxe/theme-default/meta`'s
// `FONTS`), each under the SIL Open Font License 1.1 (`@ngfxe/ui-tokens`'s tests hold every font to it).

import { FONTS } from "@ngfxe/theme-default/meta";

/** Names as a sentence lists them: `A`, `A and B`, `A, B and C`. */
function listed(names: readonly string[]): string {
  const last = names.at(-1);
  if (last === undefined) return "";
  return names.length === 1 ? last : `${names.slice(0, -1).join(", ")} and ${last}`;
}

/** The credits' line on the text's fonts. */
export function letteringWords(fonts: readonly string[] = FONTS): string {
  return `Text: ${listed(fonts)}, ${fonts.length > 1 ? "each " : ""}under the SIL Open Font License 1.1.`;
}
