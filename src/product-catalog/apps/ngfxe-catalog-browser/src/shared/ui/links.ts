// SPDX-License-Identifier: MPL-2.0
// The links' looks: in running text, in a list, in a breadcrumb and as a whole card.

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cardButton } from "@ngfxe/ui-kit/components/card";
import { textLinkClass } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";

/** A link's hit band: the kit's, grown round a link smaller than the band that reaches round a note's line (a
 *  finger's 44 px) to that size each way, centred on its words. */
export const BAND =
  "after:-inset-x-[max(0.25rem,(var(--text-note--line-height)_+_2*var(--spacing-hit-text)_-_100%)/2)] after:-inset-y-[max(var(--spacing-hit-text),(var(--text-note--line-height)_+_2*var(--spacing-hit-text)_-_100%)/2)]";

/** A link in running text. */
export const LINK = cn(textLinkClass("action"), BAND);
/** A link set close beside others (a statement's markers): the kit's band alone, so none covers its neighbour. */
export const TIGHT_LINK = textLinkClass("action");
/** A name in a list or table that links: the text colour, the primary colour on hover. */
export const QUIET_LINK = cn(textLinkClass("quiet"), BAND);
/** A short name in a table cell that links: its band reaches a finger's width beside its words. */
export const CELL_LINK = cn(
  QUIET_LINK,
  "after:-inset-x-[max(var(--spacing-hit-text),(var(--text-note--line-height)_+_2*var(--spacing-hit-text)_-_100%)/2)]",
);
/** A link in the breadcrumb above a page. */
export const CRUMB_LINK = CELL_LINK;
/** A card that is one link: the kit's clickable card, the focus ring round it. */
export const LINK_CARD = cn(interactive({ focus: "outside", icon: "none" }), cardButton, "text-card-foreground");
