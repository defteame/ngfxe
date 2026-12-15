// SPDX-License-Identifier: MPL-2.0
// What the gallery's and the timeline's cards share: their frame, and the sizes they are placed by (their words' height
// from the theme's line heights, read again when the density changes; their pictures' from the chosen size).

import { cardButton } from "@ngfxe/ui-kit/components/card";

import { type Details, cardLines } from "../../../model/details.ts";
import { useTokenPx } from "../../../shared/lib/virtual.ts";

/** The card's frame: the kit's clickable card, the selection's on the open or ticked card, the focus ring round it. */
export const CARD = `${cardButton} group/card relative overflow-hidden has-[a:focus-visible]:outline-(length:--focus-width) has-[a:focus-visible]:outline-offset-(--focus-offset) has-[a:focus-visible]:outline-ring has-[a:focus-visible]:outline-solid data-[selected=true]:border-selected-border data-[selected=true]:hover:border-selected-border data-[ticked=true]:border-selected-border data-[ticked=true]:hover:border-selected-border data-[ticked=true]:bg-selected-card`;

/** A gallery card's picture: a phone is taller than wide. */
export const pictureHeight = (width: number): number => Math.round(width * 1.15);

/** The height of a card's words for these details (`CardDetails.tsx`'s lines and padding). */
export function useWordsHeight(details: Details, dense: boolean): number {
  const title = useTokenPx("--text-card-title--line-height");
  const note = useTokenPx("--text-note--line-height");
  const lines = cardLines(details.fields);
  if (lines.length === 0) return 0;
  const titled = !dense && lines[0]?.[0] === "model";
  // the padding: `py-2` on a gallery card, `py-1` on the timeline's
  const pad = dense ? 8 : 16;
  return Math.ceil(pad + (titled ? title : 0) + (lines.length - (titled ? 1 : 0)) * note);
}

/** A timeline card's words' width: wider for more, or longer, lines. */
export function wordsWidth(details: Details): number {
  const lines = cardLines(details.fields);
  if (lines.length === 0) return 0;
  return lines.length > 6 ? 176 : lines.length > 3 || lines.some((l) => l.length > 1) ? 150 : 104;
}
