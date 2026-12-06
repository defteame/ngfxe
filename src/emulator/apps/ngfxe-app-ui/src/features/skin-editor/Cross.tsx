// SPDX-License-Identifier: MPL-2.0
// A point's image across the mirror's axis: a teal ×, cased (`./glyphs.ts`).

import { CROSS, type Data, useMarkScale } from "./glyphs";
import { CasedPath } from "./CasedPath";

/** A mirror image of a point: a teal ×, cased. */
export function Cross({ at, k, data }: { at: readonly [number, number]; k: number; data?: Data }) {
  const h = ((CROSS * useMarkScale()) / 2) * k;
  const [x, y] = at;
  const d = `M ${String(x - h)} ${String(y - h)} L ${String(x + h)} ${String(y + h)} M ${String(x - h)} ${String(y + h)} L ${String(x + h)} ${String(y - h)}`;
  return <CasedPath d={d} role="mirror" width={2} {...(data === undefined ? {} : { data })} />;
}
