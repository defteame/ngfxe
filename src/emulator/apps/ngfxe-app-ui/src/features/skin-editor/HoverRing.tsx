// SPDX-License-Identifier: MPL-2.0
// The ring round a hovered mark, in the mark's own colour, cased (`./glyphs.ts`).

import { MARKS, type MarkKind, HOVER, EDGE, type Data, useMarkScale } from "./glyphs";
import { CasedPath } from "./CasedPath";

/** A circle of radius `r` about `at` as path data. */
export function circleOf(at: readonly [number, number], r: number): string {
  return `M ${String(at[0] - r)} ${String(at[1])} a ${String(r)} ${String(r)} 0 1 0 ${String(2 * r)} 0 a ${String(r)} ${String(r)} 0 1 0 ${String(-2 * r)} 0`;
}

/** The ring round a hovered mark of `kind`: 2 px in the mark's colour, 3 px outside it, cased. */
export function HoverRing({
  at,
  k,
  kind,
  data,
}: {
  at: readonly [number, number];
  k: number;
  kind: MarkKind;
  data?: Data;
}) {
  const scale = useMarkScale();
  const { role, size } = MARKS[kind];
  const r = ((size * scale) / 2 + EDGE / 2 + HOVER.gap * scale + HOVER.width / 2) * k;
  return <CasedPath d={circleOf(at, r)} role={role} width={HOVER.width} {...(data === undefined ? {} : { data })} />;
}
