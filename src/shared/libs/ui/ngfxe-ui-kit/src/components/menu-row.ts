// SPDX-License-Identifier: MPL-2.0
// The menu spec for the anchored menus (`./dropdown-menu.tsx`, `./menubar.tsx`): a row a target tall with its icon,
// its words, and at its end a shortcut and a tick where a choice is on; a group's label in the rows' inset; a
// separator; the surface as wide as its widest row, between a floor and a cap (20rem, or the room left). A two-line
// row (`menu-item-note` under its title) keeps its icon on the title's line and wraps the note. The cursor's row
// (keyboard's or pointer's) takes the hover step; the keyboard's carries the focus ring inside it too.

import { interactive } from "./interactive";
import { FLOATING } from "./surface";

/** A menu's row: a target's height, a finger's 44 px under a coarse pointer whatever the density (a touch laptop's);
 *  the ring inside it where the keyboard moved to it, never where the pointer did (the highlight alone there:
 *  `../open-focus.ts`'s `data-input`). */
export const MENU_ITEM = `${interactive({ focus: "inside", icon: "none", dim: false })} relative flex min-h-target cursor-default pointer-coarse:min-h-finger items-center gap-2 rounded-sm px-2 py-1.5 text-body select-none in-data-[input=pointer]:focus-visible:outline-none data-[disabled]:dim-off data-[highlighted]:bg-hover data-[highlighted]:text-hover-foreground has-[[data-slot=menu-item-note]]:items-start [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-icon-sm has-[[data-slot=menu-item-note]]:[&>svg]:mt-[calc((var(--text-body--line-height)-var(--spacing-icon-sm))/2)]`;

/** A row's colours: its icons muted, or a destructive row's words and icons in its colour (its shortcut stays muted). */
export const MENU_ITEM_TONE = {
  default: "[&_svg:not([class*='text-'])]:text-muted-foreground",
  destructive:
    "text-destructive data-[highlighted]:bg-destructive-tint data-[highlighted]:text-destructive [&>svg]:!text-destructive",
} as const;

/** The tick on a chosen row, at its end (after its shortcut, where it has one); its icon in the one blue. Drawn on
 *  every row that can be chosen and hidden on those that are not, so its room is kept and their shortcuts line up. */
export const MENU_TICK =
  "ml-auto flex shrink-0 items-center data-[state=unchecked]:invisible [[data-slot$=shortcut]~&]:ml-0";

/** A row's shortcut: muted in every row, gone under a finger. */
export const MENU_SHORTCUT =
  "ml-auto pl-6 font-sans text-micro text-muted-foreground tabular-nums whitespace-nowrap pointer-coarse:hidden";

/** A group's label, in the rows' inset. */
export const MENU_LABEL = "px-2 py-1.5 section-label";

/** The line between groups, across the menu. */
export const MENU_SEPARATOR = "-mx-1 my-1 h-px bg-border";

/** A menu's surface, as wide as its widest row between its floor and its cap (each family adds the cap from the room
 *  its trigger leaves, and its height and motion). */
export const MENU_SURFACE = `z-(--z-popover) w-max min-w-48 overflow-x-hidden overflow-y-auto overscroll-contain p-1 ${FLOATING}`;
