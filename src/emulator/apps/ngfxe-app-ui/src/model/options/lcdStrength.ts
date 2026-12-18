// SPDX-License-Identifier: MPL-2.0
// How strongly *Realistic LCD* shows on a monochrome display (`lcd_strength`, its *Strength*): the grid, the shadow and
// the grain together, percent of the display's own values.

import { DEFAULT_OPTIONS, LCD_STRENGTH_MAX, LCD_STRENGTH_MIN, LCD_STRENGTH_STEP } from "@ngfxe/core";

import type { PhoneOptions } from "../../core/types";

/** Its slider: the least, the most and a step. */
export const LCD_STRENGTH = { min: LCD_STRENGTH_MIN, max: LCD_STRENGTH_MAX, step: LCD_STRENGTH_STEP } as const;

/** The strength a phone's display is drawn at: its options', within the range. */
export function lcdStrengthOf(options: Pick<PhoneOptions, "lcd_strength">): number {
  const n = options.lcd_strength;
  return Math.min(LCD_STRENGTH.max, Math.max(LCD_STRENGTH.min, Number.isFinite(n) ? n : DEFAULT_OPTIONS.lcd_strength));
}
