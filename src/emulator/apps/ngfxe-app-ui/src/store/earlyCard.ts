// SPDX-License-Identifier: MPL-2.0
// Home's card of the Android app's early version (`../features/home/EarlyCard.tsx`), spread into `store.ts`: shown until
// its close button is pressed, noted in the page's preferences as the vote's card is (`./voteCard.ts`).

import type { Prefs } from "../model/privacy/seen";
import type { EarlyCardSlice } from "./state";

/** The preference that notes the card closed. */
export const EARLY_CARD_KEY = "ngfxe.home.early";

export function earlyCardSlice(
  set: (patch: Pick<EarlyCardSlice, "earlyCardClosed">) => void,
  prefs: Prefs,
): EarlyCardSlice {
  return {
    earlyCardClosed: prefs.get(EARLY_CARD_KEY) === "closed",
    closeEarlyCard() {
      prefs.set(EARLY_CARD_KEY, "closed");
      set({ earlyCardClosed: true });
    },
  };
}
