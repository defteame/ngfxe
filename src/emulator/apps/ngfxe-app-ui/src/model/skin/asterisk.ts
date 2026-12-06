// SPDX-License-Identifier: MPL-2.0
// The asterisk printed on the drawn phone's star key (`../../features/phone/face/DrawnPhone.tsx`): drawn rather than
// typed — a font's is small and sits high, and a larger one's text box overflows the key — six arms of one width with
// round ends, one filled shape, as tall as the figures beside it.

import { roundHundredths } from "../../shared/lib/round";

/** A number for a path: two decimals at most. */
const n = roundHundredths;

/** The asterisk centred at `(cx, cy)`, its arms `r` long from the middle and `w` wide: three bars through the middle,
 *  one upright and two at 60° to it, each with round ends — a path of three closed shapes, filled as their union. */
export function asteriskPath(cx: number, cy: number, r: number, w: number): string {
  const h = w / 2;
  const len = Math.max(0, r - h);
  return [90, 30, 150]
    .map((deg) => {
      const a = (deg * Math.PI) / 180;
      const [dx, dy] = [Math.cos(a), -Math.sin(a)];
      const [nx, ny] = [-dy, dx];
      const p = (along: number, side: number) => `${n(cx + dx * along + nx * side)} ${n(cy + dy * along + ny * side)}`;
      return `M${p(len, h)}L${p(-len, h)}A${n(h)} ${n(h)} 0 0 1 ${p(-len, -h)}L${p(len, -h)}A${n(h)} ${n(h)} 0 0 1 ${p(len, h)}Z`;
    })
    .join("");
}
