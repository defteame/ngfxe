// SPDX-License-Identifier: MPL-2.0
// The pixel grid over a photo at the canvas's close zooms (`./pixels.ts`).

import { useId } from "react";
import { PIXEL_GRID_FROM, type Pair } from "./viewport";

/** The pixel grid over the part `[x0, y0, x1, y1]` of a picture `size` big that the canvas shows at `zoom` (module
 *  head), in the picture's pixels under the canvas's transform; nothing below 8:1. */
export function PixelGrid({ zoom, shown, size }: { zoom: number; shown: readonly number[]; size: Pair }) {
  // an id a `url()` takes as it is
  const id = `pixel-grid-${useId().replace(/[^\w-]/g, "")}`;
  if (zoom < PIXEL_GRID_FROM) return null;
  const [x0, y0, x1, y1] = [
    Math.max(0, Math.floor(shown[0] ?? 0)),
    Math.max(0, Math.floor(shown[1] ?? 0)),
    Math.min(size[0], Math.ceil(shown[2] ?? 0)),
    Math.min(size[1], Math.ceil(shown[3] ?? 0)),
  ];
  if (x1 <= x0 || y1 <= y0) return null;
  const px = 1 / zoom;
  return (
    <g aria-hidden="true" pointerEvents="none" data-pixel-grid="">
      <defs>
        <pattern id={id} width={1} height={1} patternUnits="userSpaceOnUse">
          {/* each pixel's top and left edge: a dark line, a light one beside it */}
          <path
            d={`M 1 ${String(px / 2)} H 0 M ${String(px / 2)} 0 V 1`}
            className="stroke-edit-rim-dark/30"
            strokeWidth={px}
            fill="none"
          />
          <path
            d={`M 1 ${String(px * 1.5)} H ${String(px)} M ${String(px * 1.5)} ${String(px)} V 1`}
            className="stroke-edit-rim-light/30"
            strokeWidth={px}
            fill="none"
          />
        </pattern>
      </defs>
      <rect x={x0} y={y0} width={x1 - x0} height={y1 - y0} fill={`url(#${id})`} />
    </g>
  );
}
