// SPDX-License-Identifier: MPL-2.0
// What the canvas draws of the mirror while it is on: the axis across the frame, tilted as the keypad stands, with its
// knob at the frame's top (the select tool moves the line and tilts the knob unless it is locked) and a chip saying how
// it was found; for the selected shapes, what mirrors them: a partner drawn dashed and marked ⇋, a symmetric shape
// marked ⇔, a pair that does not answer marked ≠ (its reason and fix are in `./MirrorPanel.tsx`), and each selected
// point's answering point as a ×. Lines and marks are in the mirror's teal, cased (`./glyphs.ts`), the axis dashed long
// where it was set by hand; the words are chips over the canvas (`./MirrorChips.tsx`). Nothing here takes the pointer.

import { useMemo } from "react";

import { outlineOf, sameShape, viewAt, type Outline, type Pt, type ShapeRef } from "../../model/skin-edit/document";
import { marksOf, sameHandle } from "../../model/skin-edit/marks";
import { axisXAt, linkOf, linksOf, partnerOf, type Links } from "../../model/skin-edit/partners";
import { mirrorFor } from "../../model/skin-edit/tools/mirrored";
import { answeringPoint } from "../../model/skin-edit/tools/points";
import { CasedLine } from "./CasedLine";
import { CasedPath } from "./CasedPath";
import { Cross } from "./Cross";
import { Mark } from "./Mark";
import { axisOfSession, docNow, useSession } from "./session";
import { pathData } from "./shapes";

/** The axis's chip: how it was found, in its first words (the whole of it is the mirror's panel's), its tilt
 *  (rounded before its sign: an upright axis reads 0.00°), locked. */
export function chipWords(words: string, hand: boolean, locked: boolean, tilt: number): string {
  const how = hand ? "set by hand" : (words.split(/ \(| from |[:,]/)[0] ?? words);
  const t = Math.round(tilt * 100) / 100;
  const deg = `${t > 0 ? "+" : ""}${(t === 0 ? 0 : t).toFixed(2)}°`;
  return `Axis · ${how} · ${deg}${locked ? " · locked" : ""}`;
}

/** A selected shape's mirror mark: the shape it stands on, its outline, its mark, whether that shape is a partner
 *  (drawn dashed) or its own mirror. */
interface Marked {
  readonly key: string;
  readonly ref: ShapeRef;
  readonly o: Outline;
  readonly mark: "⇋" | "⇔" | "≠";
  readonly partner: boolean;
}

/** The mirror's marks as the canvas draws them now (null: mirror mode off, or `shown` false). */
export interface MirrorDrawn {
  readonly top: Pt;
  readonly bottom: Pt;
  readonly hand: boolean;
  readonly locked: boolean;
  readonly chip: string;
  /** The axis's x at a height of the picture. */
  readonly axisX: (y: number) => number;
  readonly marks: readonly Marked[];
  readonly images: readonly { readonly key: string; readonly at: Pt }[];
}

/** The mirror's marks at `zoom` while mirror mode is on and `shown`. */
export function useMirrorMarks(zoom: number, shown: boolean): MirrorDrawn | null {
  const on = useSession((s) => s.mirror) && shown;
  const doc = useSession(docNow);
  const view = useSession((s) => s.view);
  const held = useSession(axisOfSession);
  const locked = useSession((s) => s.axisLocked);
  const selection = useSession((s) => s.selection);
  const gesture = useSession((s) => s.gesture);
  // the links as the selection's marks show them: decided again once a gesture is let go
  const links: Links | null = useMemo(
    () => (on && !gesture ? linksOf(doc, view, held.axis) : null),
    [on, gesture, doc, view, held.axis],
  );
  if (!on) return null;
  const v = viewAt(doc, view);
  if (v === undefined) return null;
  const [, fy, , fh] = v.frame;
  const axisX = (y: number) => axisXAt(held.axis, y);
  const tilt = (Math.atan2(held.axis.dir[0], held.axis.dir[1]) * 180) / Math.PI;
  const marks: Marked[] = [];
  for (const r of selection.shapes) {
    const l = links === null ? undefined : linkOf(links, r);
    if (l === undefined) continue;
    if (l.kind === "self") {
      const o = outlineOf(doc, r);
      if (o !== undefined)
        marks.push({
          key: `self-${r.kind}-${String(r.index)}`,
          ref: r,
          o,
          mark: l.why === null ? "⇔" : "≠",
          partner: false,
        });
      continue;
    }
    const other = partnerOf(l, r);
    if (selection.shapes.some((x) => sameShape(x, other))) continue;
    const o = outlineOf(doc, other);
    if (o === undefined) continue;
    marks.push({
      key: `partner-${other.kind}-${String(other.index)}`,
      ref: other,
      o,
      mark: l.why === null ? "⇋" : "≠",
      partner: true,
    });
  }
  // each selected point's answering point: on its partner, or inside a shape that is its own partner
  const images: { key: string; at: Pt }[] = [];
  const m = links === null ? null : mirrorFor({ mirror: on, ...(held.hand ? { axis: held.axis } : {}), view, doc });
  for (const n of selection.nodes) {
    if (n.handle.kind !== "point" || n.hole === true || m === null) continue;
    const theirs = answeringPoint(m, doc, n.shape, n.handle.i);
    if (theirs === undefined) continue;
    const o = outlineOf(doc, theirs.shape, theirs.hole);
    const at =
      o === undefined
        ? undefined
        : marksOf(o, { zoom, selected: [] }).find((x) => sameHandle(x.handle, theirs.handle))?.at;
    const other = theirs.shape;
    if (at !== undefined) images.push({ key: `${other.kind}-${String(other.index)}-${String(images.length)}`, at });
  }
  return {
    top: [axisX(fy), fy],
    bottom: [axisX(fy + fh), fy + fh],
    hand: held.hand,
    locked,
    chip: chipWords(held.words, held.hand, locked, tilt),
    axisX,
    marks,
    images,
  };
}

/** The mirror's lines and marks, in the picture's pixels under the canvas's transform at `zoom`. */
export function MirrorMarks({ drawn, zoom }: { drawn: MirrorDrawn | null; zoom: number }) {
  if (drawn === null) return null;
  const k = 1 / Math.max(zoom, 1e-6);
  return (
    <g data-mirror="" className="pointer-events-none">
      <CasedLine
        a={drawn.top}
        b={drawn.bottom}
        role="mirror"
        width={1.5}
        {...(drawn.hand ? { dash: "10 5" } : {})}
        data={{ "data-axis": drawn.hand ? "hand" : "found" }}
      />
      {drawn.locked ? null : <Mark kind="knob" at={drawn.top} k={k} on={false} data={{ "data-axis-knob": "" }} />}
      {drawn.marks.map((m) => (
        <g key={m.key} data-mirror-of={`${m.ref.kind}:${String(m.ref.index)}`} data-mirror-mark={m.mark}>
          {m.partner ? (
            <CasedPath d={pathData(m.o)} role="mirror" width={1.5} dash="5 3" data={{ "data-partner": "" }} />
          ) : null}
        </g>
      ))}
      {drawn.images.map((d) => (
        <Cross key={d.key} at={d.at} k={k} data={{ "data-mirror-image": "" }} />
      ))}
    </g>
  );
}
