// SPDX-License-Identifier: MPL-2.0
// The signs drawn in lines on the drawn phone's keys: the project's own line drawings, each in a box of 24 units, one
// line weight for all, its ends and corners round. A sign is as tall as `HEIGHT` whatever its box's height, its middle on
// the key's (where the prints of a key beside the disc go: `features/phone/face/DrawnPhone.tsx`), on whole pixels.

import type { Arrow, LineMark } from "./keys";

/** A sign: its lines as path data, and the box they fill, `[left, top, right, bottom]` (a flat one's is as high as its
 *  neighbours', so its lines are no larger). */
interface Lines {
  readonly d: string;
  readonly box: readonly [number, number, number, number];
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

/** A sign's lines, and where they go for a key whose middle is `(cx, cy)` on a drawn phone of unit `u`: an SVG
 *  transform of its box. */
export function markPlace(mark: LineMark, cx: number, cy: number, u: number): { d: string; transform: string } {
  const {
    d,
    box: [left, top, right, bottom],
  } = LINES[mark];
  const s = Math.max(LEAST, Math.round(HEIGHT * u)) / (bottom - top);
  const x = Math.round(cx - ((left + right) / 2) * s);
  const y = Math.round(cy - ((top + bottom) / 2) * s);
  return { d, transform: `translate(${x} ${y}) scale(${Math.round(s * 10_000) / 10_000})` };
}
