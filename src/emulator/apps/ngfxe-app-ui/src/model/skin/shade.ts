// SPDX-License-Identifier: MPL-2.0
// The frame's shade on a monochrome display's glass (`docs/formats/skin.md#shade`) is part of the picture's pixels, and
// it goes with *Realistic LCD*: where the option is off the picture is drawn without it, masked off the windows it
// shades (`SkinView.shade`: each screen's box and the holes round it), so the flat pixels show with no darker band
// along the frame. A colour display has no such option and keeps its picture whole.

import type { Face, SkinView } from "../../core/types";
import { glassOf } from "./layout";

/** The CSS mask that leaves `view`'s picture out of the windows it shades, where `face`'s main display is monochrome
 *  and *Realistic LCD* is off (`realistic` false); null where the picture is drawn whole. */
export function shadeMask(face: Face, view: Pick<SkinView, "size" | "shade">, realistic: boolean): string | null {
  const windows = view.shade ?? [];
  if (realistic || windows.length === 0 || glassOf(face) === null) return null;
  const [w, h] = [String(view.size[0]), String(view.size[1])];
  const box = `width="${w}" height="${h}"`;
  const cut = windows.map((o) => `<path d="${o.d}"/>`).join("");
  // the windows black in a white mask: the picture's own alpha kept round them, none within. The cutout shaded every
  // pixel a window touches (`docs/formats/skin.md#cutout`), so each reaches a picture pixel past its outline: the
  // edge's pixels, darkened with the rest, go too, and the frame meets the flat glass with no line between
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" ${box} preserveAspectRatio="none">` +
    `<mask id="m"><rect ${box} fill="white"/><g fill="black" stroke="black" stroke-width="2" stroke-linejoin="round">` +
    `${cut}</g></mask><rect ${box} mask="url(#m)"/></svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
