// SPDX-License-Identifier: MPL-2.0
// An instance's card in words: its DSP, and when it was last used.

import type { PhoneCard } from "../../core/types";
import { ago } from "./words";

/** An instance's DSP, in a word. */
export function dspWord(p: Pick<PhoneCard, "lle">): string {
  return p.lle ? "LLE DSP" : "HLE DSP";
}

/** When an instance was last used: `used today`, `used 3 days ago`, `not used yet`. */
export function lastUsed(p: Pick<PhoneCard, "started" | "memory">): string {
  if (p.started > 0) return `used ${ago(p.started)}`;
  return p.memory ? "used before" : "not used yet";
}
