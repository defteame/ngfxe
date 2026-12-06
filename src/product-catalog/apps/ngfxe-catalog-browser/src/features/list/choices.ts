// SPDX-License-Identifier: MPL-2.0
// What a person chooses once for every list: the pictures' size, and what each card view's cards say. The address's
// choice wins; else the one kept in this browser, which each new choice replaces.

import {
  type CardView,
  DEFAULT_DETAILS,
  type Details,
  detailsText,
  presetDetails,
  readDetails,
} from "../../model/details.ts";
import type { ThumbSize } from "../../model/thumbs.ts";
import { usePref } from "../../store/prefs.ts";

/** The pictures' size: the address's, else the kept one; the setter keeps it. */
export function usePictureSize(fromAddress: ThumbSize | null = null): [ThumbSize, (size: ThumbSize) => void] {
  const [own, keep] = usePref("thumb");
  return [fromAddress ?? own, keep];
}

/** A card view's details: the address's, else the kept ones; the setter keeps them. */
export function useDetails(view: CardView, fromAddress: Details | null): [Details, (d: Details) => void] {
  const [stored, keep] = usePref(`details.${view}`);
  const own = readDetails(stored) ?? presetDetails(DEFAULT_DETAILS);
  return [fromAddress ?? own, (d) => keep(detailsText(d))];
}
