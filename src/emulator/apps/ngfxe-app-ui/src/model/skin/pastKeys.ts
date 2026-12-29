// SPDX-License-Identifier: MPL-2.0
// Whether a picture's keys are so many that a screen reader is given a step past them.

/** The most keys a phone without a keyboard has on one picture, with room to spare. */
const FEW = 40;

export function worthPassing(keys: number): boolean {
  return keys > FEW;
}
