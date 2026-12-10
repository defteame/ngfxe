// SPDX-License-Identifier: MPL-2.0
// Home's card of the vote for the next phone (`../features/home/VoteCard.tsx`), spread into `store.ts`: shown until its
// close button is pressed, then never again in this browser (on this computer, the desktop app's), noted in the page's
// preferences as the privacy notice's seen flag is. Where the preferences keep nothing (storage refused, as in a private
// window), closed for the page's life.

import type { Prefs } from "../model/privacy/seen";
import type { VoteCardSlice } from "./state";

/** The preference that notes the card closed. */
export const VOTE_CARD_KEY = "ngfxe.home.vote";

export function voteCardSlice(
  set: (patch: Pick<VoteCardSlice, "voteCardClosed">) => void,
  prefs: Prefs,
): VoteCardSlice {
  return {
    voteCardClosed: prefs.get(VOTE_CARD_KEY) === "closed",
    closeVoteCard() {
      prefs.set(VOTE_CARD_KEY, "closed");
      set({ voteCardClosed: true });
    },
  };
}
