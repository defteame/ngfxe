// SPDX-License-Identifier: MPL-2.0
// The status bar's hint while the phone's sound is not heard: the browser holds it back (the autoplay rule, or an
// interruption), with what brings it back, by how the person works the page (a tap on a touch screen, a click or key
// elsewhere); or the computer has no sound output (the desktop app). Where no bar shows the hint (a phone's window, or
// a bar with no room), a short toast says it once per hold.

/** What brings the sound back on a touch screen: the hint's, the sound sign's and the toast's words. */
export const TAP_FOR_SOUND = "Tap anywhere for sound";

/** The hint's words: `touch`, the person works the page by touch (`../../shared/layout/touch.ts`). */
export function heldHint(touch: boolean): string {
  return touch ? TAP_FOR_SOUND : "Click for sound";
}

/** The hint and the toast while the computer has no sound output: it comes back by itself. */
export const NO_OUTPUT = "No sound output on this computer";

/** How long the held-sound toast stays at most, ms (a tap, or the sound let through, ends it first). */
export const HELD_TOAST_MS = 4000;

/** The held-sound toast at a change of the hold (`was` → `now`, with the phone's sound on): shown once a hold begins
 *  where no bar shows the hint (`hintShown`), hidden when the sound is let through; null: nothing to do. */
export function heldToast(was: boolean, now: boolean, hintShown: boolean): "show" | "hide" | null {
  if (now && !was) return hintShown ? null : "show";
  if (was && !now) return "hide";
  return null;
}
