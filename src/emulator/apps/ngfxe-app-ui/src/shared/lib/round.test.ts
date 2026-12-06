// SPDX-License-Identifier: MPL-2.0
// A number to two decimals at most.

import { expect, it } from "vitest";

import { roundHundredths } from "./round";

it("rounds to hundredths, a half up", () => {
  expect(roundHundredths(8.734)).toBe(8.73);
  expect(roundHundredths(0.125)).toBe(0.13);
  expect(roundHundredths(-0.125)).toBe(-0.12);
  expect(roundHundredths(6)).toBe(6);
});
