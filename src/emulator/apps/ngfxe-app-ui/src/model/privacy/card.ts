// SPDX-License-Identifier: MPL-2.0
// Where the phone's view shows the privacy card (`PhonePrivacyCard.tsx`), so it covers neither the phone's screen nor
// its keys: beside the phone at the stage's top left, where the stage leaves room (a computer's window, as the camera
// and microphone asks stand at its right); else above the phone (an upright phone's window, or a window the expanded
// menu narrows), the phone fitted into what is left until the card is closed. The room beside is reckoned with the
// stage's whole height; a card above goes beside only with a margin more than it needs, so it never flips back and
// forth.

/** The card's measures, CSS pixels: its least and most width beside the phone, its inset from the stage's corner, the
 *  gap kept from the phone, and the extra margin a card above needs to go beside. */
export const CARD = { least: 256, most: 352, inset: 12, gap: 12, margin: 32 } as const;

export type CardPlace = "beside" | "above";

/** Where the card stands now (`now`: where it stood, null when first shown) and its width beside the phone.
 *  `beside(extra)`: the free width at the phone's left, CSS pixels, with the stage `extra` pixels taller (the card's
 *  room above given back while it stands there; `above`: that room). */
export function cardPlace(
  beside: (extra: number) => number,
  now: CardPlace | null,
  above: number,
): { place: CardPlace; width: number } {
  const free = beside(now === "above" ? above : 0) - CARD.inset - CARD.gap;
  const need = CARD.least + (now === "above" ? CARD.margin : 0);
  return free >= need ? { place: "beside", width: Math.min(CARD.most, free) } : { place: "above", width: 0 };
}
