// SPDX-License-Identifier: MPL-2.0
// *Try other emulators*: the top bars' button (Home's and a running phone's), the Settings menu's item where a bar has
// no room, a running phone's Help menu's and the palette's, each opening one dialog of other people's emulators
// (`@ngfxe/brand/project`'s `OTHER_EMULATORS`), a card each with its site and its source. A link's words say where it
// goes; its whole name, for a screen reader, holds them and says whose it is too, and how it opens
// (`../vote/words.ts`).

import type { OtherEmulator } from "@ngfxe/brand/project";
import { opensIn } from "../vote/words";

/** The button's words, and the menus' and the palette's. */
export const EMULATORS_WORDS = "Try other emulators";

/** The dialog's title, and the line under it. */
export const EMULATORS_TITLE = "Other emulators";
export const EMULATORS_DESCRIPTION = "Other projects by the amazing community";

/** What the palette also finds it by. */
export const EMULATORS_KEYWORDS = ["dct-3", "dct3", "retro-phone", "other phones"];

/** A card's line of whose it is. */
export function byLine(e: OtherEmulator): string {
  return `by ${e.author}`;
}

/** A card's link to its site: its words, and its whole name. */
export function siteWords(e: OtherEmulator): string {
  return `Open ${e.siteHost}`;
}
export function siteName(e: OtherEmulator, desktop: boolean): string {
  return `${siteWords(e)}, the ${e.name}'s site ${opensIn(desktop)}`;
}

/** A card's link to its source: its words, and its whole name. */
export function sourceWords(e: OtherEmulator): string {
  return `Source on ${e.sourceHost}`;
}
export function sourceName(e: OtherEmulator, desktop: boolean): string {
  return `${e.name}'s source on ${e.sourceHost} ${opensIn(desktop)}`;
}
