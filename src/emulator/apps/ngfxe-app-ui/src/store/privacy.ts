// SPDX-License-Identifier: MPL-2.0
// The privacy notice's slice, spread into `store.ts`: where the notice was shown (Home, the phone view's card, Privacy's
// dialog), noted in the page's preferences (`../model/privacy/seen.ts`) so the phone view shows its card once, only to
// a browser that saw it nowhere. What the preferences cannot keep (storage refused, as in a private window) is kept for
// the page's life.

import { noteSeen, takeCard, type Prefs } from "../model/privacy/seen";
import type { PrivacySlice } from "./state";

export function privacySlice(prefs: Prefs): PrivacySlice {
  /** The page's own memory of the notice shown, for a browser whose storage keeps nothing. */
  let shown = false;
  /** The phone session the card was last decided for, and the answer. */
  let card: { session: number; shows: boolean } | null = null;
  return {
    notePrivacy(at) {
      shown = true;
      noteSeen(prefs, at);
    },
    privacyCardFor(session) {
      if (card?.session === session) return card.shows;
      const shows = !shown && takeCard(prefs);
      shown = true;
      card = { session, shows };
      return shows;
    },
  };
}
