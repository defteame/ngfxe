// SPDX-License-Identifier: MPL-2.0
// The keypad's pairs by the face's key names, the fit's own (`ngfxe_skin::fit::symmetry::PAIRS` and `CENTRE`): each
// left key and its right partner, and the keys of the middle column, each its own mirror image. The axis's frame
// (`./axis.ts`) is found from them, and mirror mode's partners (`./partners.ts`) take them first.

/** The symmetric pairs, by the face's key names: each left key and its right partner. */
export const PAIRS: readonly (readonly [string, string])[] = [
  ["1", "3"],
  ["4", "6"],
  ["7", "9"],
  ["*", "#"],
  ["send", "end"],
  ["lsk", "rsk"],
  ["left", "right"],
];

/** The keys of the middle column, each its own mirror image. */
export const CENTRE: readonly string[] = ["2", "5", "8", "0", "up", "down", "select"];

/** A key's mirror partner (its own name for a key of the middle column), if it has one. */
export function partner(key: string): string | undefined {
  for (const [a, b] of PAIRS) {
    if (a === key) return b;
    if (b === key) return a;
  }
  return CENTRE.includes(key) ? key : undefined;
}
