// SPDX-License-Identifier: MPL-2.0
// One mark of the editing model's drawn in its glyph, its id as the model writes it (`./ringMarks.ts`).

import type { Pt } from "../../model/skin-edit/document";
import { handleId, type Mark as EditMark } from "../../model/skin-edit/marks";
import { Mark } from "./Mark";
import { KIND } from "./ringMarks";

/** One mark of the editing model's drawn: its glyph at its place, solid where `on`, its id as the
 *  canvas writes it (`prefix`: a cap's hole's marks' `hole-`), a rounded corner facing `corner`. */
export function OneMark({
  m,
  k,
  on,
  prefix,
  corner,
}: {
  m: EditMark;
  k: number;
  on: boolean;
  prefix: string;
  corner?: Pt;
}) {
  const id = `${prefix}${handleId(m.handle)}`;
  const toward: Pt | undefined = corner === undefined ? undefined : [corner[0] - m.at[0], corner[1] - m.at[1]];
  return (
    <Mark
      kind={KIND[m.glyph]}
      at={m.at}
      k={k}
      on={on}
      {...(m.glyph === "rounded" && toward !== undefined ? { toward } : {})}
      data={{
        "data-handle": id,
        "data-on": on ? "" : undefined,
        "data-kind": m.glyph,
      }}
    />
  );
}
