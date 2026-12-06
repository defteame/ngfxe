// SPDX-License-Identifier: MPL-2.0
// The Feel row's words (`../../core/haptics.ts`, `../../store/feel.ts`): the note under its choices and the buzz
// level's text.

import type { Feel } from "../../core/haptics";

/** The note under the Feel choices: where an iPhone's tick comes (a no-break space keeps its last two words
 *  together). Null elsewhere; the choices say the rest. */
export function feelLine(feel: Feel): string | null {
  if (feel.tick === "vibrate") return null;
  if (feel.tick === "tap") return "On iPhone the tick comes as you lift your finger.";
  return null;
}

/** The buzz's line where the phone's own sound is off. */
export const BUZZ_SOUND_OFF = "No buzz without sound.";

/** The buzz's level as written beside its slider: `−10 dB`, the minus sign's own character (not the hyphen). */
export function buzzLevelWords(db: number): string {
  return `${db < 0 ? "−" : ""}${Math.abs(db)} dB`;
}

/** The buzz's level as a screen reader says it (its `aria-valuetext`): `minus 10 decibels` — the sign and the unit
 *  in words, where a screen reader may pass over the minus sign or spell the unit out letter by letter. */
export function buzzLevelSpoken(db: number): string {
  const n = Math.abs(db);
  return `${db < 0 ? "minus " : ""}${n} ${n === 1 ? "decibel" : "decibels"}`;
}
