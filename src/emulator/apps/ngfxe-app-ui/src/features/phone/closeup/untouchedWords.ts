// SPDX-License-Identifier: MPL-2.0
// What the page says on a display that takes no touch, once it was pressed (`./UntouchedNote.tsx`): what to press
// instead, as the view has it.

const INSTEAD = {
  /** The phone's own buttons stand beside the display. */
  buttons: "Use the four buttons beside the display.",
  /** The view has none of them: the display's words stand for them. */
  words: "Press the words at the display's edge.",
  arrows: "Use the arrows.",
} as const;

/** What presses the words the display has at its edge; null: it has none. */
export type Instead = "buttons" | "words" | null;

/** A display lower than this on the page, CSS pixels, has no room for more than the short words. */
const LOW = 120;

/** The sentences, each on a line of its own where one line has no room for both; `high`: the display's height on the
 *  page. */
export const untouchedWords = (by: Instead, high: number): readonly string[] =>
  high < LOW ? ["No touch here"] : ["This display takes no touch.", INSTEAD[by ?? "arrows"]];
