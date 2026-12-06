// SPDX-License-Identifier: MPL-2.0
// Whether and how many of LLE mode's whole sounds a phone keeps (`keep_sounds`, *Keep captured sounds*; `sounds_kept`,
// *Captured sounds kept*), in the page's list and the phone's folder: the newest, the oldest let go first. A phone that
// does not say keeps them as its host does: in a browser, yes; in the desktop app, not until a person turns it on.

import { DEFAULT_OPTIONS, KEEP_SOUNDS_DESKTOP, KEEP_SOUNDS_WEB, SOUNDS_KEPT_MAX, SOUNDS_KEPT_MIN } from "@ngfxe/core";

import type { PhoneOptions } from "../../core/types";
import { inDesktop } from "../../core/env";

export const SOUNDS_KEPT_CHOICES = [5, 10, 20, 50, 100] as const;

/** Whether a phone keeps its captured sounds: its choice, else its host's (`desktop`: the desktop app's window). */
export function soundsOn(options: Pick<PhoneOptions, "keep_sounds">, desktop: boolean = inDesktop()): boolean {
  return options.keep_sounds ?? (desktop ? KEEP_SOUNDS_DESKTOP : KEEP_SOUNDS_WEB);
}

/**
 * How many sounds a phone keeps: the running phone's (within its range), else a new phone's; none while it keeps none
 * (`soundsOn`).
 */
export function soundsKeptOf(phone: { options: PhoneOptions } | null, desktop: boolean = inDesktop()): number {
  if (!soundsOn(phone?.options ?? DEFAULT_OPTIONS, desktop)) return 0;
  const n = phone?.options.sounds_kept ?? DEFAULT_OPTIONS.sounds_kept;
  return Math.min(SOUNDS_KEPT_MAX, Math.max(SOUNDS_KEPT_MIN, Number.isFinite(n) ? n : DEFAULT_OPTIONS.sounds_kept));
}

/** `sounds` (oldest first) kept to the newest `kept`: those kept, and how many were let go. */
export function keptSounds<T>(sounds: readonly T[], kept: number): { sounds: T[]; letGo: number } {
  const letGo = Math.max(0, sounds.length - kept);
  return { sounds: sounds.slice(letGo), letGo };
}
