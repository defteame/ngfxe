// SPDX-License-Identifier: MPL-2.0
// What a phone says of its sound once its sound processor has met something ngfxe does not know and left it out
// (`PhoneStatus.dsp_left_out`): the phone runs on, and what it plays may be wrong. Nothing is promised: a new start does
// not always mend it.

/** The notice, once a run: what may happen, and why. */
export const LEFT_OUT = "Sounds and films may play wrong from here on";
export const LEFT_OUT_WHY = "ngfxe can't run everything this phone's sound processor does yet.";

/** The Status tab's row, for as long as the phone has left something out. */
export const LEFT_OUT_ROW = { label: "Sounds and films", value: "May play wrong", tone: "warn" } as const;
