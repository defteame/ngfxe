// SPDX-License-Identifier: MPL-2.0
// The vote for the next phone and the roadmap (`@ngfxe/brand/project`'s addresses), as the app names them: Home's card
// (`../../features/home/VoteCard.tsx`), its question and its two links, and Help's two items. A link's whole name, for
// a screen reader, starts with its words and says where it goes and how it opens: a new tab in a browser, the system's
// browser from the desktop app (the other emulators' links too, `../emulators/words.ts`).

import { REPOSITORY_HOST } from "@ngfxe/brand/project";

/** Home's card's question, before its links. */
export const VOTE_QUESTION = "Which phone should ngfxe run next?";

/** The vote: Home's link and Help's item. */
export const VOTE_WORDS = "Vote for the next phone";

/** The roadmap: Home's link, and Help's item. */
export const ROADMAP_LINK = "See the roadmap";
export const ROADMAP_WORDS = "Roadmap";

/** Where each is. */
export const VOTE_HOST = "StrawPoll";
export const ROADMAP_HOST = REPOSITORY_HOST;

/** The name of the × of Home's card, which hides the card for good. */
export const VOTE_CLOSE = "Close the note about the vote";

/** How an outside page opens, as a link's whole name ends: a new tab in a browser, the system's browser from the
 *  desktop app and the Android app (`app`). */
export function opensIn(app: boolean): string {
  return `(opens in ${app ? "your browser" : "a new tab"})`;
}

/** A link's whole name for a screen reader: its words first, where it is, and how it opens. */
export function outsideName(words: string, host: string, app: boolean): string {
  return `${words}, on ${host} ${opensIn(app)}`;
}
