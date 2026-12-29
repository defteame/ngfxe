// SPDX-License-Identifier: MPL-2.0
// Whose the keyboard is after a click. A browser leaves it with the button clicked, where a phone's key presses nothing
// (`./keyRoute.ts`): a digit typed after a click on the menu's Pause would be lost. So a control worked by the mouse
// or a finger hands the keyboard to the phone, and one worked by the keyboard keeps it, for the next Tab or Space.

import { isTextEntry, STAGE } from "./keyRoute";

/** What a click works and is then done with. A slider is not: the arrow keys go on from where the mouse left it. */
const DONE_WITH =
  'button, a[href], summary, input[type="checkbox"], input[type="radio"], input[type="button"], [role="button"], [role="switch"], [role="checkbox"], [role="radio"], [role="tab"]';

/** Controls that keep the keyboard: the title of a menu, which gives it back itself as the menu closes; a row of a list
 *  the arrow keys walk, and the browser of the phone's files around such rows; whatever stands in a window or a menu,
 *  which has the keyboard while it is open; the phone's own. */
const KEEPS = `[aria-haspopup], [data-row], [data-files], [role="menu"], [role="dialog"], [role="alertdialog"], [role="listbox"], ${STAGE}`;

/** The control a click works and is then done with, which hands the keyboard to the phone: a pointer's click (a key's
 *  has no count); null for any other. */
export function doneWith({ detail, target }: Pick<MouseEvent, "detail" | "target">): Element | null {
  if (detail === 0 || !(target instanceof Element)) return null;
  const control = target.closest(DONE_WITH);
  return control === null || isTextEntry(control) || control.closest(KEEPS) !== null ? null : control;
}
