// SPDX-License-Identifier: MPL-2.0
// Reshape's reach: a magenta ring round the spot it pulls (`./ringMarks.ts`).

import type { Pt } from "../../model/skin-edit/document";
import { CasedPath } from "./CasedPath";
import { circleD } from "./ringMarks";

/** Reshape's reach: a ring of radius `r` picture pixels round the spot pulled, in the guides' magenta. */
export function ReachRing({ ring }: { ring: { readonly at: Pt; readonly r: number } | null | undefined }) {
  if (ring === undefined || ring === null || !(ring.r > 0)) return null;
  return <CasedPath d={circleD(ring.at, ring.r)} role="guide" width={1.5} data={{ "data-reach-ring": "" }} />;
}
