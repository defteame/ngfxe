// SPDX-License-Identifier: MPL-2.0
// The floating surfaces (`docs/architecture/ui.md#outlines`): what floats over the page carries the floating edge
// (`--edge`) on the popover's fill and one of two shadows, the menu's where it is anchored (a menu, a popover, a toast,
// a card or chip over the stage), the overlay's where it is modal (a dialog, a sheet, the page's drop target). A page
// takes these for a surface the kit has no component for, its size and padding its own.

/** An anchored floating surface: a menu's, a popover's, a card's or a chip's over the stage. */
export const FLOATING = "rounded-lg border border-edge bg-popover text-popover-foreground shadow-menu";

/** A modal floating surface: a dialog's, a sheet's, the page's drop target. */
export const MODAL = "rounded-xl border border-edge bg-popover text-popover-foreground shadow-overlay";
