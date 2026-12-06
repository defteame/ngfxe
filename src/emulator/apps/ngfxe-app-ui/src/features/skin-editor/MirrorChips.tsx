// SPDX-License-Identifier: MPL-2.0
// The mirror's words over the canvas (`./MirrorMarks.tsx` draws its lines and marks): the axis's chip and each selected
// shape's mirror mark, as chips (`./CanvasChip.tsx`), ≠ in the warning tone. Each chip takes the first of its spots
// whole in the canvas's room, clear of the marks and of the chips placed before it (`./guideLabels.ts`'s `chipSpot`);
// where none is clear it is left out (the line at the editor's foot says the same in words).

import type { Pt } from "../../model/skin-edit/document";
import { extentOf } from "../../model/skin-edit/geom";
import { CanvasChip, type ChipRole } from "./CanvasChip";
import type { Data } from "./glyphs";
import { chipSpot, type Box, type ChipSpot } from "./guideLabels";
import type { MirrorDrawn } from "./MirrorMarks";

/** How far a chip keeps from what it stands beside, screen pixels; how far from the axis it stands. */
const GAP = 4;
const BESIDE = 12;

/** A chip placed: its words, its role, where it stands and its box on the screen. */
export interface PlacedChip extends ChipSpot {
  readonly key: string;
  readonly words: string;
  readonly role: ChipRole;
  readonly box: Box;
  readonly data: Data;
}

/** The mirror's chips placed on a canvas whose room is `room` (`[x, y, w, h]`, screen pixels): the axis's beside its
 *  knob (or lower down its line, where the knob is under a bar), each shape its own mirror's beside the axis above
 *  the shape (or below it), each partner's above its middle (or below); clear of `avoid` (the marks drawn, by
 *  `clear` px) and of `boxes` and of one another. */
export function mirrorChips(
  drawn: MirrorDrawn | null,
  toScreen: (p: Pt) => Pt,
  avoid: readonly Pt[],
  boxes: readonly Box[],
  room: Box,
  clear: number,
): PlacedChip[] {
  if (drawn === null) return [];
  const placed: PlacedChip[] = [];
  const taken = (): Box[] => [...boxes, ...placed.map((c) => c.box)];
  const knob = toScreen(drawn.top);
  const low = Math.max(knob[1], room[1]) + 2 * GAP;
  const axis = chipSpot(
    [
      { at: [knob[0] + BESIDE, knob[1] + 2 * GAP], place: "below-start" },
      { at: [knob[0] - BESIDE, knob[1] + 2 * GAP], place: "below-end" },
      { at: [knob[0] + BESIDE, low], place: "below-start" },
      { at: [knob[0] - BESIDE, low], place: "below-end" },
    ],
    drawn.chip,
    [...avoid, knob],
    taken(),
    room,
    clear,
  );
  if (axis !== null)
    placed.push({ ...axis, key: "axis", words: drawn.chip, role: "mirror", data: { "data-axis-chip": "" } });
  for (const m of drawn.marks) {
    const [x0, y0, x1, y1] = extentOf(m.o);
    const top = m.partner ? toScreen([(x0 + x1) / 2, y0]) : toScreen([drawn.axisX(y0), y0]);
    const foot = m.partner ? toScreen([(x0 + x1) / 2, y1]) : toScreen([drawn.axisX(y1), y1]);
    const spots: ChipSpot[] = m.partner
      ? [
          { at: [top[0], top[1] - GAP], place: "above" },
          { at: [foot[0], foot[1] + GAP], place: "below" },
        ]
      : [
          { at: [top[0] + BESIDE, top[1] - GAP], place: "above-start" },
          { at: [top[0] - BESIDE, top[1] - GAP], place: "above-end" },
          { at: [foot[0] + BESIDE, foot[1] + GAP], place: "below-start" },
          { at: [foot[0] - BESIDE, foot[1] + GAP], place: "below-end" },
        ];
    const spot = chipSpot(spots, m.mark, avoid, taken(), room, clear);
    if (spot !== null)
      placed.push({
        ...spot,
        key: m.key,
        words: m.mark,
        role: m.mark === "≠" ? "warning" : "mirror",
        data: { "data-mirror-chip": m.mark, "data-mirror-chip-of": `${m.ref.kind}:${String(m.ref.index)}` },
      });
  }
  return placed;
}

/** The mirror's chips as `mirrorChips` placed them. */
export function MirrorChips({ chips }: { chips: readonly PlacedChip[] }) {
  return (
    <>
      {chips.map((c) => (
        <CanvasChip key={c.key} at={c.at} role={c.role} place={c.place} data={c.data}>
          {c.words}
        </CanvasChip>
      ))}
    </>
  );
}
