// SPDX-License-Identifier: MPL-2.0
// The radius beside its dot while it is dragged (`./ringMarks.ts`); under a finger, raised clear of the fingertip.

import type { Pt } from "../../model/skin-edit/document";
import { CanvasChip } from "./CanvasChip";
import { chipSpot, type Box, type ChipSpot } from "./guideLabels";

/** How far above the dot the readout stands under a finger, CSS pixels: a fingertip's height. */
export const FINGER_LIFT_PX = 48;

/** How far right or left of the dot the readout starts, CSS pixels. */
const BESIDE_PX = 12;

/** The radius beside its dot while it is dragged, at the screen point `toScreen` gives for its place; raised clear of
 *  a finger (`finger`). It takes the first side of the dot (right, left; above, or below for a mouse) clear of the
 *  marks in `avoid` and the chips in `boxes`, inside `room`; the first where none is. */
export function RadiusReadout({
  readout,
  toScreen,
  finger = false,
  avoid = [],
  boxes = [],
  room,
}: {
  readout: { readonly at: Pt; readonly words: string } | null | undefined;
  toScreen: (p: Pt) => Pt;
  finger?: boolean;
  avoid?: readonly Pt[];
  boxes?: readonly Box[];
  room?: Box;
}) {
  if (readout === undefined || readout === null) return null;
  const [x, at] = toScreen(readout.at);
  const y = finger ? at - FINGER_LIFT_PX : at;
  const first: ChipSpot = { at: [x + BESIDE_PX, y], place: "above-start" };
  const spots: ChipSpot[] = [
    first,
    { at: [x - BESIDE_PX, y], place: "above-end" },
    ...(finger
      ? []
      : ([
          { at: [x + BESIDE_PX, y + BESIDE_PX], place: "below-start" },
          { at: [x - BESIDE_PX, y + BESIDE_PX], place: "below-end" },
        ] as const)),
  ];
  const spot = room === undefined ? first : (chipSpot(spots, readout.words, avoid, boxes, room) ?? first);
  return (
    <CanvasChip at={spot.at} role="control" place={spot.place} data={{ "data-radius-readout": "" }}>
      {readout.words}
    </CanvasChip>
  );
}
