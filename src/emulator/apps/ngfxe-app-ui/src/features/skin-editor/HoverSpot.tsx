// SPDX-License-Identifier: MPL-2.0
// A hovered side or rounded corner's arc: its line thickened in the points' blue, a hollow spot where a double click
// adds a point. Cased (`./glyphs.ts`); never the guides' magenta.

import { EDGE, type Data, useMarkScale } from "./glyphs";
import { CasedPath } from "./CasedPath";
import { circleOf } from "./HoverRing";

/** A hovered side's line, CSS pixels. */
const SIDE_WIDTH = 3;

/** The spot on a hovered side, CSS pixels across. */
const SPOT = 6;

/** A hovered side or arc: its drawn piece `d` thickened in the points' blue (`data` on it), a hollow spot at `at`. */
export function HoverSpot({ d, at, k, data }: { d: string; at: readonly [number, number]; k: number; data?: Data }) {
  const r = ((SPOT * useMarkScale()) / 2) * k;
  return (
    <>
      <CasedPath d={d} role="point" width={SIDE_WIDTH} {...(data === undefined ? {} : { data })} />
      <CasedPath
        d={circleOf(at, r)}
        role="point"
        fill="fill-edit-rim-light"
        width={EDGE}
        data={{ "data-side-spot": "" }}
      />
    </>
  );
}
