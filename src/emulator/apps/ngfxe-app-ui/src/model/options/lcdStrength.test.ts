// SPDX-License-Identifier: MPL-2.0
// How strongly Realistic LCD shows: a phone's own choice within the range, the display's own where it has none.

import { expect, it } from "vitest";

import { LCD_STRENGTH, lcdStrengthOf } from "./lcdStrength";
import { defaultOptions } from "./options";

it("is a phone's own within the range, and the display's own values on a new phone", () => {
  expect(lcdStrengthOf(defaultOptions())).toBe(100);
  expect(lcdStrengthOf({ lcd_strength: 75 })).toBe(75);
  expect(lcdStrengthOf({ lcd_strength: 0 })).toBe(LCD_STRENGTH.min);
  expect(lcdStrengthOf({ lcd_strength: 1000 })).toBe(LCD_STRENGTH.max);
  expect(lcdStrengthOf({ lcd_strength: NaN })).toBe(100);
  // the display's own is one of the slider's places
  expect((100 - LCD_STRENGTH.min) % LCD_STRENGTH.step).toBe(0);
});
