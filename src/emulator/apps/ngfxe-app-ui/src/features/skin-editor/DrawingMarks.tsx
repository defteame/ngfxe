// SPDX-License-Identifier: MPL-2.0
// A shape being drawn: the Pen's outline with its points, rubber band and close ring (`./ringMarks.ts`).

import { handleId, marksOf } from "../../model/skin-edit/marks";
import { readRing } from "../../model/skin-edit/ring-edit";
import type { Preview } from "../../model/skin-edit/tools/tool";
import { casingWidth, DECOR, MARKS, RIM, useMarkScale } from "./glyphs";
import { CasedLine } from "./CasedLine";
import { CasedPath } from "./CasedPath";
import { CLOSE_RING_GAP, circleD } from "./ringMarks";
import { drawingData, pathData } from "./shapes";
import { OneMark } from "./OneMark";

/** The close ring's line, CSS pixels. */
const CLOSE_WIDTH = 1.5;

/** A shape being drawn, at `zoom`. */
export function DrawingMarks({ preview, zoom }: { preview: Preview | null | undefined; zoom: number }) {
  const scale = useMarkScale();
  if (preview === undefined || preview === null) return null;
  const k = 1 / Math.max(zoom, 1e-6);
  const o = preview.outline;
  if (preview.drawing !== true)
    return (
      <CasedPath
        d={pathData(o)}
        role="point"
        fill="fill-edit-point/10"
        width={1.5}
        dash="4 3"
        data={{ "data-drawing": "" }}
      />
    );
  const points = o.kind === "ring" ? readRing(o.ring) : [];
  const last = points.at(-1);
  const marks = marksOf(o, { zoom, selected: [] }).filter((m) => m.handle.kind === "point");
  const ring = (MARKS.corner.size / 2 + CLOSE_RING_GAP) * scale * k;
  return (
    <g data-handles="drawing">
      <CasedPath
        d={o.kind === "ring" ? drawingData(o.ring) : pathData(o)}
        role="point"
        width={1.5}
        data={{ "data-drawing": "open" }}
      />
      {last !== undefined && preview.open !== undefined ? (
        <CasedLine a={last.at} b={preview.open} role="point" width={1.5} dash="4 3" data={{ "data-rubber-band": "" }} />
      ) : null}
      {marks.map((m) => {
        const corner = m.glyph === "rounded" && m.handle.kind === "point" ? points[m.handle.i]?.at : undefined;
        return (
          <g key={handleId(m.handle)}>
            <OneMark m={m} k={k} on={false} prefix="" {...(corner === undefined ? {} : { corner })} />
          </g>
        );
      })}
      {preview.close === undefined ? null : (
        // cased as a mark is, a light rim outside its dark one, so that it reads on a dark body as on a light one
        <>
          <path
            d={circleD(preview.close, ring)}
            className="fill-none stroke-edit-rim-light"
            strokeWidth={casingWidth(CLOSE_WIDTH) + 2 * RIM}
            vectorEffect="non-scaling-stroke"
            {...DECOR}
          />
          <CasedPath
            d={circleD(preview.close, ring)}
            role="point"
            width={CLOSE_WIDTH}
            data={{ "data-close-ring": "" }}
          />
        </>
      )}
    </g>
  );
}
