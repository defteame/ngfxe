// SPDX-License-Identifier: MPL-2.0
// What is said while the phone's sound is not heard. The browser holds it back (the autoplay rule, or an interruption):
// what brings it back, by how the person works the page (a tap on a touch screen, a click or key elsewhere), once a
// hold in the page's one place for such words (`../../features/phone/stage/SoundNote.tsx`). Or the computer has no sound
// output (the desktop app): the status bar's hint, and where no bar shows that, a short toast.

import { where } from "../library/words";

/** What brings the sound back on a touch screen: the note's and the sound sign's words. */
export const TAP_FOR_SOUND = "Tap anywhere for sound";

/** The note's words: `touch`, the person works the page by touch (`../../shared/layout/touch.ts`). */
export function heldHint(touch: boolean): string {
  return touch ? TAP_FOR_SOUND : "Click for sound";
}

/** The hint and the toast while the host has no sound output: it comes back by itself. */
export const NO_OUTPUT = `No sound output ${where(true).onHere}`;

/** How long either is said at most, ms (a tap, or the sound heard again, ends it first). */
export const HELD_SAID_MS = 4000;

/** The toast of a missing output at a change (`was` → `now`, with the phone's sound on): shown as the output goes where
 *  no bar shows the hint (`hintShown`), hidden when one is back; null: nothing to do. */
export function outputToast(was: boolean, now: boolean, hintShown: boolean): "show" | "hide" | null {
  if (now && !was) return hintShown ? null : "show";
  if (was && !now) return "hide";
  return null;
}
