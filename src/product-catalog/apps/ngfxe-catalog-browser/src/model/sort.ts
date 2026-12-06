// SPDX-License-Identifier: MPL-2.0
// The pages' natural order: digits read as numbers ("ZB-10" after "ZA-9"), as `sort-cases.json` pins it.

const exact = new Intl.Collator("en", { numeric: true });
const folded = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

/** Designators, model names and builds; case breaks a tie. */
export const natural = (a: string, b: string): number => exact.compare(a, b);

/** A field's values and labels, where case and accents make no difference. */
export const naturalFolded = (a: string, b: string): number => folded.compare(a, b);
