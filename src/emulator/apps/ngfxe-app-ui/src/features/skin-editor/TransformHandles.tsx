// SPDX-License-Identifier: MPL-2.0
// The selection's handles to scale and turn it (`./ringMarks.ts`).

import type { Pt } from "../../model/skin-edit/document";
import type { TransformId } from "../../model/skin-edit/tools/transform";
import { CasedLine } from "./CasedLine";
import { CasedPath } from "./CasedPath";
import { Mark } from "./Mark";

/** The selection's transform handles, each where `transformHandlesOf` puts it, at `zoom`: the eight white squares,
 *  the turn knob with its line down to the top side's middle; round a `group` of shapes, a dashed line joining the
 *  corners, so that what they scale is seen. */
export function TransformHandles({
  handles,
  zoom,
  group = false,
}: {
  handles: readonly { readonly id: TransformId; readonly at: Pt }[];
  zoom: number;
  group?: boolean;
}) {
  if (handles.length === 0) return null;
  const k = 1 / Math.max(zoom, 1e-6);
  const n = handles.find((h) => h.id === "n");
  const turn = handles.find((h) => h.id === "turn");
  const corners = (["nw", "ne", "se", "sw"] as const).map((id) => handles.find((h) => h.id === id)?.at);
  const box = corners.every((c) => c !== undefined)
    ? `M ${corners.map((c) => `${String(c[0])} ${String(c[1])}`).join(" L ")} Z`
    : null;
  return (
    <g data-transforms="">
      {group && box !== null ? (
        <CasedPath d={box} role="neutral" width={1} dash="4 3" data={{ "data-selection-box": "" }} />
      ) : null}
      {n !== undefined && turn !== undefined ? (
        <CasedLine a={n.at} b={turn.at} role="neutral" width={1} data={{ "data-transform-line": "" }} />
      ) : null}
      {handles.map((h) => (
        <g key={h.id}>
          <Mark kind={h.id === "turn" ? "turn" : "box"} at={h.at} k={k} on={false} data={{ "data-transform": h.id }} />
        </g>
      ))}
    </g>
  );
}
