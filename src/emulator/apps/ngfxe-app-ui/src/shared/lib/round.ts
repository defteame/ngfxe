// SPDX-License-Identifier: MPL-2.0
// A number rounded for the page: to whole hundredths, as fields, path data and kept settings carry it.

/** `v` to two decimals at most (`Math.round`'s: a half goes up). */
export function roundHundredths(v: number): number {
  return Math.round(v * 100) / 100;
}
