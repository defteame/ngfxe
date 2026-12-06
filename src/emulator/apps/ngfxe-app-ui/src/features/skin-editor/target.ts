// SPDX-License-Identifier: MPL-2.0
// A finger's targets: where the person works by touch (`shared/layout/touch.ts`: the main pointer a finger's, or the
// last press a finger's), every control of the editor's chrome is 44 CSS pixels each way at least (`--spacing-target`)
// — a tool, a bar's button, a row of the structure, its ⋯ and its Place, Undo and Redo, a rail — and the structure's
// rows keep their words' room. Under a mouse the kit's own sizes hold, a comfortable page's included.

import { useTouch } from "../../shared/layout/touch";

/** A control's least size under a finger. */
export const TARGET = "min-h-target min-w-target";

/** A row's least height under a finger (a row is as wide as its list). */
export const ROW_TARGET = "min-h-target";

/** The classes that make a control a finger's size where the person works by touch, else none. */
export function useTarget(): { control: string | undefined; row: string | undefined } {
  return useTouch() ? { control: TARGET, row: ROW_TARGET } : { control: undefined, row: undefined };
}
