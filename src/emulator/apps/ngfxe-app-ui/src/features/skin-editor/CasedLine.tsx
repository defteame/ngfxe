// SPDX-License-Identifier: MPL-2.0
// A straight line drawn cased over the picture (`./glyphs.ts`: one colour a role, every line cased).

import { casingWidth, DECOR, lineStroke, type Data, type MarkRole } from "./glyphs";

/** A straight line from `a` to `b`, cased (`CasedPath`'s). */
export function CasedLine({
  a,
  b,
  role,
  width,
  dash,
  data,
}: {
  a: readonly [number, number];
  b: readonly [number, number];
  role: MarkRole;
  width: number;
  dash?: string;
  data?: Data;
}) {
  const at = { x1: a[0], y1: a[1], x2: b[0], y2: b[1] };
  return (
    <>
      <line
        {...at}
        className="stroke-edit-rim-dark"
        strokeWidth={casingWidth(width)}
        strokeLinecap="round"
        vectorEffect="non-scaling-stroke"
        {...DECOR}
      />
      <line
        {...at}
        className={lineStroke(role)}
        strokeWidth={width}
        strokeDasharray={dash}
        strokeLinecap="round"
        vectorEffect="non-scaling-stroke"
        {...data}
      />
    </>
  );
}
