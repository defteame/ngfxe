// SPDX-License-Identifier: MPL-2.0
// Whose the keyboard is after a click. A browser leaves it with the button clicked, where a phone's key presses nothing
// (`./keyRoute.ts`): a digit typed after a click on the menu's Pause would be lost. So a control worked by the mouse
// or a finger hands the keyboard to the phone, and one worked by the keyboard keeps it, for the next Tab or Space. So
// does a click on plain ground of the menu's panel, which would hold the keyboard with no use for it.

import { isTextEntry, STAGE } from "./keyRoute";

/** What a click works and is then done with. A slider is not: the arrow keys go on from where the mouse left it. */
const DONE_WITH =
  'button, a[href], summary, input[type="checkbox"], input[type="radio"], input[type="button"], [role="button"], [role="switch"], [role="checkbox"], [role="radio"], [role="tab"]';

/** Controls that keep the keyboard: the title of a menu, which gives it back itself as the menu closes; a row of a list
 *  the arrow keys walk, and the browser of the phone's files around such rows; whatever stands in a window or a menu,
 *  which has the keyboard while it is open; the phone's own. */
const KEEPS = `[aria-haspopup], [data-row], [data-files], [role="menu"], [role="dialog"], [role="alertdialog"], [role="listbox"], ${STAGE}`;

/** What has the keyboard after a click beside every control. A menu section's body, which has it where its section was
 *  asked for too (Tab goes on from there): a browser gives it the keyboard for a click on its ground or its words, and
 *  Safari for one on a button, which it never focuses. And a group the arrow keys walk (choices, tabs, the menus'
 *  titles), for a click between two of its controls: a key goes on to one of them at once, so the group itself has the
 *  keyboard by a pointer alone. */
const GROUND = '[data-section-body], [role="radiogroup"], [role="tablist"], [role="menubar"]';

/** A control that is off, which a browser sends no click. */
const OFF = ":is(button, input, select, textarea):disabled";

/** Where a click leaves the keyboard with nothing more to do there, for the phone to take from: the control it worked
 *  and is done with, and the ground of the menu's panel, if that `had` the keyboard as the click came. None for a key's
 *  click (it has no count), a control that keeps the keyboard, or words just selected, whose copy is the next key. */
export function doneWith(
  { detail, target }: Pick<MouseEvent, "detail" | "target">,
  had: Element | null = null,
): readonly Element[] {
  if (detail === 0 || !(target instanceof Element)) return [];
  const control = target.closest(DONE_WITH);
  if (control !== null && (isTextEntry(control) || control.closest(KEEPS) !== null)) return [];
  const selected = control === null && document.getSelection()?.isCollapsed === false;
  const ground = had?.matches(GROUND) === true && had.closest(KEEPS) === null && !selected ? had : null;
  return [control, ground].filter((e) => e !== null);
}

/** Whether the keyboard (`at`) is still where a click left it (`from`, by `doneWith`), or went with a control the click
 *  took off the page: a button of a menu's section that shows another section. */
export function leftWith(from: readonly Element[], at: Element | null): boolean {
  if (at !== null && at !== at.ownerDocument.body) return from.includes(at);
  return from.some((e) => !e.isConnected);
}

/** Whether the keyboard came to `at` by a press on a control that is off: to the ground around it (`GROUND`),
 *  with no click to follow that would hand it on. The press was on `pressed` or, where the browser tells the page of
 *  none on such a control (Firefox), on the one the pointer is over. */
export function pressedOff(pressed: EventTarget | null, at: EventTarget | null): boolean {
  if (!(at instanceof Element) || !at.matches(GROUND) || at.closest(KEEPS) !== null) return false;
  if (pressed instanceof Element && at.contains(pressed.closest(OFF))) return true;
  return at.querySelector(`${OFF}:hover`) !== null;
}
