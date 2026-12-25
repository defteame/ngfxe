// SPDX-License-Identifier: MPL-2.0
// The signs drawn in lines on the drawn phone's keys: the project's own line drawings, each in a box of 24 units, one
// line weight for all, its ends and corners round. A sign is as tall as `HEIGHT` whatever its box's height, its middle on
// the key's (where the prints of a key beside the disc go: `features/phone/face/DrawnPhone.tsx`), on whole pixels.

import type { LineMark } from "./keys";

/** A sign: its lines as path data, and the box they fill, `[left, top, right, bottom]`. */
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
  // a pencil on the slant, its point at the lower left, a line across under its end
  edit: {
    d: "M3.6 20.4L5 15.2L15.9 4.3A1.5 1.5 0 0 1 18 4.3L19.7 6A1.5 1.5 0 0 1 19.7 8.1L8.8 19ZM13.4 6.8L17.2 10.6",
    box: [3.6, 3.6, 20.4, 20.4],
  },
  // a ring open at its top, a stroke in the opening
  power: { d: "M8 6.6A7.4 7.4 0 1 0 16 6.6M12 3.4V11.4", box: [4.4, 3.4, 19.6, 20.2] },
};

/** A sign's height on a key, in the drawn phone's unit; at least `LEAST` CSS pixels. */
const HEIGHT = 5.2;
const LEAST = 11;

/** The lines' weight, in the box's units. */
export const MARK_WEIGHT = 1.7;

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
