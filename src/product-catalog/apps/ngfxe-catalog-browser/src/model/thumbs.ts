// SPDX-License-Identifier: MPL-2.0
// The thumbnail size: one setting, in four steps, for every view that shows phones small. It is in the URL
// (`thumb=`), so a bookmark keeps it; the last one chosen is kept in the browser and applies where the URL has none.
// M, the default, is large enough to tell a phone at a glance.

/** Each size: its name, the height of a phone's picture in a table row, a timeline card or a list of carriers, and a
 *  gallery card's width (its picture 1.15 times as tall), in CSS pixels. */
const SIZES = [
  { size: "s", words: "Small", row: 36, card: 148 },
  { size: "m", words: "Medium", row: 88, card: 184 },
  { size: "l", words: "Large", row: 128, card: 240 },
  { size: "xl", words: "Extra large", row: 176, card: 312 },
] as const;

export type ThumbSize = (typeof SIZES)[number]["size"];

export const THUMB_SIZES: readonly ThumbSize[] = SIZES.map((s) => s.size);

export const DEFAULT_THUMB: ThumbSize = "m";

const each = <T>(of: (s: (typeof SIZES)[number]) => T) =>
  Object.fromEntries(SIZES.map((s) => [s.size, of(s)])) as Readonly<Record<ThumbSize, T>>;

/** The height of a phone's picture in a table row, a timeline card or a list of carriers. */
export const THUMB_PX = each((s) => s.row);

/** A gallery card's width at each size. */
export const CARD_PX = each((s) => s.card);

/** Each size's name. */
export const THUMB_WORDS = each((s) => s.words);

/** The width of a phone's picture for a given height, to fit a phone's proportions. */
export function thumbWidth(height: number): number {
  return Math.round(height * 0.62);
}

/** A size from its URL form, or null for anything else. */
export function readThumb(text: string | null | undefined): ThumbSize | null {
  return THUMB_SIZES.find((s) => s === text) ?? null;
}
