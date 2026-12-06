// SPDX-License-Identifier: MPL-2.0
// A path drawn as a cased line over the picture (`./glyphs.ts`: one colour a role, every line cased).

import type { SVGProps } from "react";
import { casingWidth, DECOR, lineStroke, type Data, type MarkRole } from "./glyphs";

/** A path drawn as a cased line: its dark under-stroke, then the line in `role`'s colour (or `className`'s,
 *  for a layer's), `width` CSS pixels wide, dashed by `dash` (a two-tone dash); `fill` its inside's class. The line's
 *  own element carries `data`. */
export function CasedPath({
  d,
  role,
  className,
  width,
  dash,
  fill = "fill-none",
  fillRule,
  data,
  casingData,
}: {
  d: string;
  role?: MarkRole;
  className?: string;
  width: number;
  dash?: string | undefined;
  fill?: string;
  fillRule?: SVGProps<SVGPathElement>["fillRule"];
  data?: Data;
  casingData?: Data;
}) {
  const line = className ?? (role === undefined ? "" : lineStroke(role));
  return (
    <>
      <path
        d={d}
        className="fill-none stroke-edit-rim-dark"
        strokeWidth={casingWidth(width)}
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
        {...DECOR}
        {...casingData}
      />
      <path
        d={d}
        fillRule={fillRule}
        className={`${fill} ${line}`}
        strokeWidth={width}
        strokeDasharray={dash}
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
        {...data}
      />
    </>
  );
}
