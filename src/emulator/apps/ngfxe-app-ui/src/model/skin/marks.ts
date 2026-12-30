// SPDX-License-Identifier: MPL-2.0
// The signs drawn on the page's keys: the project's own drawings, each in a box of 24 units. Most are in lines, one
// weight for all, their ends and corners round; those a phone prints solid on its keys (a face's `marks`: the Nokia
// 7710's, measured on its photograph) are filled. A sign is as tall as `HEIGHT` whatever its box's height, its middle on
// the key's (where the prints of a key beside the disc go: `features/phone/face/DrawnPhone.tsx`), on whole pixels.

import type { Arrow, LineMark } from "./keys";

/** A sign: its lines as path data, and the box they fill, `[left, top, right, bottom]` (a flat one's is as high as its
 *  neighbours', so its lines are no larger). */
interface Lines {
  readonly d: string;
  readonly box: readonly [number, number, number, number];
  /** Its path is an area, no line. */
  readonly filled?: true;
  /** Of a sign that says nothing by itself: where its key's name goes beside it, and the sign's own top and bottom. */
  readonly word?: Word;
}

/** See `Lines.word`. */
interface Word {
  readonly at: "under" | "over";
  readonly ink: readonly [number, number];
}

const LINES: Readonly<Record<LineMark, Lines>> = {
  // four squares
  menu: {
    d: "M4.4 4.4H10V10H4.4ZM14 4.4H19.6V10H14ZM4.4 14H10V19.6H4.4ZM14 14H19.6V19.6H14Z",
    box: [4.4, 4.4, 19.6, 19.6],
  },
  // a house, its roof past its walls
  home: { d: "M3.8 11.6L12 4.4L20.2 11.6M6.4 9.4V19.6H17.6V9.4", box: [3.8, 4.4, 20.2, 19.6] },
  // a pencil on the slant, its point at the lower left, a line across under its end
  edit: {
    d: "M3.6 20.4L5 15.2L15.9 4.3A1.5 1.5 0 0 1 18 4.3L19.7 6A1.5 1.5 0 0 1 19.7 8.1L8.8 19ZM13.4 6.8L17.2 10.6",
    box: [3.6, 3.6, 20.4, 20.4],
  },
  // a ring open at its top, a stroke in the opening
  power: { d: "M8 6.6A7.4 7.4 0 1 0 16 6.6M12 3.4V11.4", box: [4.4, 3.4, 19.6, 20.2] },
  // a microphone on its foot
  voice: {
    d: "M9 6.6A3 3 0 0 1 15 6.6V11.4A3 3 0 0 1 9 11.4ZM5.8 11A6.2 6.2 0 0 0 18.2 11M12 17.2V20.4M8.6 20.4H15.4",
    box: [5.8, 3.6, 18.2, 20.4],
  },
  // a loudspeaker, two waves before it
  volume: {
    d: "M3.6 9.4H7.2L12 5.2V18.8L7.2 14.6H3.6ZM15.6 9A4.6 4.6 0 0 1 15.6 15M18.2 6.4A8.4 8.4 0 0 1 18.2 17.6",
    box: [3.6, 5.2, 20.6, 18.8],
  },
  // a hand radio: its body, the aerial at its corner, two lines of its loudspeaker
  talk: { d: "M7.4 8.6H16.6V20.4H7.4ZM15 8.6V3.6M10.4 12.4H13.6M10.4 15.6H13.6", box: [7.4, 3.6, 16.6, 20.4] },
  // a keyboard's: a broad arrow up; an arrow to a stop on the left over one to the right; an arrow down and back; an
  // arrow to the left
  shift: { d: "M12 4.2L19.6 11.8H15.6V19.8H8.4V11.8H4.4Z", box: [4.4, 4.2, 19.6, 19.8] },
  tab: {
    d: "M4 4.6V11.4M20 8H4.6M8 4.8L4.6 8L8 11.2M20 12.6V19.4M4 16H19.4M16 12.8L19.4 16L16 19.2",
    box: [4, 4.6, 20, 19.4],
  },
  enter: { d: "M19 5.4V14.6H5.4M9.4 10.6L5.4 14.6L9.4 18.6", box: [5.4, 5, 19, 19] },
  back: { d: "M20 12H4.4M9 7.4L4.4 12L9 16.6", box: [4.4, 4.4, 20, 19.6] },
  // a keyboard's arrow keys: a solid head on a stem
  arrow_up: {
    d: "M12 4.6L17 11.2H13.1V19.4H10.9V11.2H7Z",
    box: [7, 4.6, 17, 19.4],
    filled: true,
  },
  arrow_down: {
    d: "M12 19.4L17 12.8H13.1V4.6H10.9V12.8H7Z",
    box: [7, 4.6, 17, 19.4],
    filled: true,
  },
  arrow_left: {
    d: "M4.6 12L11.2 7V10.9H19.4V13.1H11.2V17Z",
    box: [4.6, 4.6, 19.4, 19.4],
    filled: true,
  },
  arrow_right: {
    d: "M19.4 12L12.8 7V10.9H4.6V13.1H12.8V17Z",
    box: [4.6, 4.6, 19.4, 19.4],
    filled: true,
  },
  // a phone's own. Three bars, a small wedge that points at the first
  bars: {
    d:
      "M8.8 5H18.8Q19.3 5 19.3 5.5V7.5Q19.3 8 18.8 8H8.8Q8.3 8 8.3 7.5V5.5Q8.3 5 8.8 5ZM8.8 10H18.8Q19.3 10 19.3 10.5V12.5" +
      "Q19.3 13 18.8 13H8.8Q8.3 13 8.3 12.5V10.5Q8.3 10 8.8 10ZM8.8 15H18.8Q19.3 15 19.3 15.5V17.5Q19.3 18 18.8 18H8.8" +
      "Q8.3 18 8.3 17.5V15.5Q8.3 15 8.8 15ZM5.2 5.1L6.7 5.7Q7.1 5.9 7.1 6.2V6.8Q7.1 7.1 6.7 7.3L5.2 7.9Q4.7 8.1 4.7 7.5V5.5" +
      "Q4.7 4.9 5.2 5.1Z",
    box: [4.7, 3.9, 19.3, 19.1],
    filled: true,
  },
  // the programs: a ring over a dot, a bow at each side that goes from the one round the other
  programs: {
    d:
      "M7.7 4.5C5.2 4.4 2.9 5.4 2.9 8C2.9 9.8 5.1 13.2 6.8 14.3C8 15 9.3 14.1 9.3 12.8C9.3 12 8.9 11.5 8.3 10.9C7.2 9.9 5.6 " +
      "8.3 5.6 6.9C5.6 5.8 6.7 5.3 7.8 5.3A0.4 0.4 0 0 0 7.7 4.5ZM16.3 19.5C18.8 19.6 21.1 18.6 21.1 16C21.1 14.2 18.9 10.8 " +
      "17.2 9.7C16 9 14.7 9.9 14.7 11.2C14.7 12 15.1 12.5 15.7 13.1C16.8 14.1 18.4 15.7 18.4 17.1C18.4 18.2 17.3 18.7 16.2 " +
      "18.7A0.4 0.4 0 0 0 16.3 19.5ZM10.9 4.4H12.7A1.9 1.9 0 0 1 14.6 6.3V8.1A1.9 1.9 0 0 1 12.7 10H10.9A1.9 1.9 0 0 1 9 " +
      "8.1V6.3A1.9 1.9 0 0 1 10.9 4.4ZM11.3 5.8A0.9 0.9 0 0 0 10.4 6.7V7.7A0.9 0.9 0 0 0 11.3 8.6H12.3A0.9 0.9 0 0 0 13.2 " +
      "7.7V6.7A0.9 0.9 0 0 0 12.3 5.8ZM9.4 16.8A2.8 2.8 0 1 0 15 16.8A2.8 2.8 0 1 0 9.4 16.8Z",
    box: [2.9, 4.4, 21.1, 19.6],
    filled: true,
  },
  // a dot: high on its key, low on it, in its middle
  dot_high: {
    d: "M8.8 7A3.2 3.2 0 1 0 15.2 7A3.2 3.2 0 1 0 8.8 7Z",
    box: [4.4, 4.4, 19.6, 19.6],
    filled: true,
    word: { at: "under", ink: [3.8, 10.2] },
  },
  dot_low: {
    d: "M8.8 17A3.2 3.2 0 1 0 15.2 17A3.2 3.2 0 1 0 8.8 17Z",
    box: [4.4, 4.4, 19.6, 19.6],
    filled: true,
    word: { at: "over", ink: [13.8, 20.2] },
  },
  dot: { d: "M8.8 12A3.2 3.2 0 1 0 15.2 12A3.2 3.2 0 1 0 8.8 12Z", box: [4.4, 4.4, 19.6, 19.6], filled: true },
  // a tall triangle that points to the left
  triangle: {
    d: "M8.2 12.4A0.6 0.6 0 0 1 8.2 11.6L13.2 5.4A1 1 0 0 1 15 6V18A1 1 0 0 1 13.2 18.6Z",
    box: [8, 4.4, 15, 19.6],
    filled: true,
  },
};

/** A sign's height on a key, in the drawn phone's unit; at least `LEAST` CSS pixels. */
const HEIGHT = 5.2;
const LEAST = 11;

/** The lines' weight, in the box's units. */
export const MARK_WEIGHT = 1.7;

/** The way a chevron points, in the same box. */
export const CHEVRON: Readonly<Record<Arrow, string>> = {
  up: "M5 15.5L12 8.5L19 15.5",
  down: "M5 8.5L12 15.5L19 8.5",
  left: "M15.5 5L8.5 12L15.5 19",
  right: "M8.5 5L15.5 12L8.5 19",
};

/** A sign's lines alone, in the box of 24 units they are drawn in. */
export const markLines = (mark: LineMark): string => LINES[mark].d;

/** Whether a sign is an area, no line. */
export const markFilled = (mark: LineMark): boolean => LINES[mark].filled === true;

/** Where the name of a key with this sign goes beside it, and the sign's own top and bottom; undefined for a sign that
 *  says what its key is by itself. */
export const markWord = (mark: LineMark): Word | undefined => LINES[mark].word;

/** A sign's lines, and where they go for a key whose middle is `(cx, cy)` on a drawn phone of unit `u`: an SVG
 *  transform of its box. */
export function markPlace(
  mark: LineMark,
  cx: number,
  cy: number,
  u: number,
): { d: string; transform: string; filled: boolean } {
  const {
    d,
    box: [left, top, right, bottom],
    filled = false,
  } = LINES[mark];
  const s = Math.max(LEAST, Math.round(HEIGHT * u)) / (bottom - top);
  const x = Math.round(cx - ((left + right) / 2) * s);
  const y = Math.round(cy - ((top + bottom) / 2) * s);
  return { d, transform: `translate(${x} ${y}) scale(${Math.round(s * 10_000) / 10_000})`, filled };
}
