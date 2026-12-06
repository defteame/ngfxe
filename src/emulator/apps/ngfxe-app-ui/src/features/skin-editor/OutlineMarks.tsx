// SPDX-License-Identifier: MPL-2.0
// An ngfxe.skin/5 outline's marks as the editing model lists them (`./ringMarks.ts`).

import type { Outline } from "../../model/skin-edit/document";
import { handleId, marksOf, sameHandle, type Handle, type MarksOf } from "../../model/skin-edit/marks";
import { readRing } from "../../model/skin-edit/ring-edit";
import { CasedLine } from "./CasedLine";
import { LAYER } from "./ringMarks";
import { OneMark } from "./OneMark";

/** An outline's marks, as `marksOf` lists them for `show`; `prefix` before each mark's id. */
export function OutlineMarks({ outline, show, prefix = "" }: { outline: Outline; show: MarksOf; prefix?: string }) {
  const k = 1 / Math.max(show.zoom, 1e-6);
  const marks = marksOf(outline, show);
  const points = outline.kind === "ring" ? readRing(outline.ring) : [];
  const on = (h: Handle) => show.selected.some((s) => sameHandle(s, h));
  const drawn = [...marks].sort((a, b) => LAYER[a.glyph] - LAYER[b.glyph]);
  return (
    <>
      {/* a handle's line to its point, a control point's to the one before it (a radius dot has none) */}
      {marks.map((m) =>
        m.from === undefined || m.glyph === "radius" ? null : (
          <CasedLine
            key={`line-${prefix}${handleId(m.handle)}`}
            a={m.from}
            b={m.at}
            role="control"
            // a handle's line as wide as the other cased lines: at 1 px its orange is lost in its casing
            width={m.glyph === "control" ? 1 : 1.5}
            data={
              m.glyph === "control"
                ? { "data-control-line": `${prefix}${handleId(m.handle)}` }
                : { "data-handle-line": `${prefix}${handleId(m.handle)}` }
            }
          />
        ),
      )}
      {drawn.map((m) => {
        const corner = m.glyph === "rounded" && m.handle.kind === "point" ? points[m.handle.i]?.at : undefined;
        return (
          <g key={`${prefix}${handleId(m.handle)}`}>
            <OneMark m={m} k={k} on={on(m.handle)} prefix={prefix} {...(corner === undefined ? {} : { corner })} />
          </g>
        );
      })}
    </>
  );
}
