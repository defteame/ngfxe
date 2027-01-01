// SPDX-License-Identifier: MPL-2.0
// Home's card of the Android app's speed (`../features/home/SpeedCard.tsx`), spread into `store.ts`: shown until
// its close button is pressed, noted in the page's preferences as the vote's card is (`./voteCard.ts`).

import type { Prefs } from "../model/privacy/seen";
import type { SpeedCardSlice } from "./state";

/** The preference that notes the card closed: under the name it had at first, so that who closed it then isn't shown it
 *  again. */
export const SPEED_CARD_KEY = "ngfxe.home.early";

export function speedCardSlice(
  set: (patch: Pick<SpeedCardSlice, "speedCardClosed">) => void,
  prefs: Prefs,
): SpeedCardSlice {
  return {
    speedCardClosed: prefs.get(SPEED_CARD_KEY) === "closed",
    closeSpeedCard() {
      prefs.set(SPEED_CARD_KEY, "closed");
      set({ speedCardClosed: true });
    },
  };
}
