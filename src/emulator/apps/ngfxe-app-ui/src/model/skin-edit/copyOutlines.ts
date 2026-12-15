// SPDX-License-Identifier: MPL-2.0
// *Copy outlines from…*: a view's screens, keys, caps, lights and moves copied from another view, mapped from that
// view's frame to this one's (the same body in another colour, or another photo). Every point and handle tip goes
// through the map, so curves stay exact; where the map keeps shapes radii scale, elsewhere rounded corners become
// tangent points first. A screen keeps its display's proportions. Each shape keeps `pinned`. Only the shapes the view
// lacks, or every shape of the lists, replacing; a move to a pose the view shows is left out and said. One step, said.

import type { Skin5Cap, Skin5Key, Skin5Light, Skin5Move, Skin5Point, Skin5Screen } from "@ngfxe/core";

import { listWords } from "./byHand";
import { listedName, setField, SHAPE_LISTS, viewAt, type Box, type Pt, type SkinDoc, type ViewRef } from "./document";
import { posesOf } from "./pictures";
import { mapRing, readRing, unrounded, writeRing } from "./ring-edit";

/** A view's lists of outlines, by their shapes' kind (`SHAPE_LISTS`'s, a hole's apart). */
export type OutlineKind = Exclude<keyof typeof SHAPE_LISTS, "hole">;

/** Every list of outlines, in the order they are said. */
const OUTLINE_KINDS: readonly OutlineKind[] = ["key", "cap", "screen", "light", "move"];

/** How far apart the two scales may be and the map still keep shapes, a share of the larger. */
const SIMILAR = 0.002;

/** The map from one frame to another: a picture's point of the one to the other's, each way's scale, whether it keeps
 *  shapes, and whether it is no map at all (one frame). */
export interface FrameMap {
  readonly at: (p: Pt) => [number, number];
  readonly sx: number;
  readonly sy: number;
  readonly similar: boolean;
  readonly same: boolean;
}

/** The map from the frame `from` to the frame `to`. */
export function frameMap(from: Box, to: Box): FrameMap {
  const [fx, fy, fw, fh] = from;
  const [tx, ty, tw, th] = to;
  const sx = fw === 0 ? 1 : tw / fw;
  const sy = fh === 0 ? 1 : th / fh;
  return {
    at: (p) => [tx + (p[0] - fx) * sx, ty + (p[1] - fy) * sy],
    sx,
    sy,
    similar: Math.abs(sx - sy) <= SIMILAR * Math.max(Math.abs(sx), Math.abs(sy)),
    same: fx === tx && fy === ty && fw === tw && fh === th,
  };
}

/** An outline through the map: each point and handle tip mapped; a radius scaled where the map keeps shapes, else its
 *  corner first written as its two tangent points. */
function mappedRing(ring: readonly Skin5Point[], m: FrameMap): Skin5Point[] {
  if (m.same) return ring.map((p) => structuredClone(p));
  let points = readRing(ring);
  if (!m.similar) {
    points = [
      ...unrounded(
        points,
        points.map((_, k) => k),
        true,
      ).points,
    ];
  }
  return writeRing(mapRing(points, m.at, () => (m.sx + m.sy) / 2));
}

/** A screen's box through the map, in whole pixels: its middle mapped, its size scaled alike both ways (by the map's
 *  mean scale where the map does not keep shapes), so that it keeps its display's proportions. */
function mappedBox(b: readonly [number, number, number, number], m: FrameMap): [number, number, number, number] {
  const [cx, cy] = m.at([b[0] + b[2] / 2, b[1] + b[3] / 2]);
  const s = m.similar ? (m.sx + m.sy) / 2 : Math.sqrt(Math.abs(m.sx * m.sy));
  const w = Math.max(1, Math.round(b[2] * s));
  const h = Math.max(1, Math.round(b[3] * s));
  return [Math.round(cx - w / 2), Math.round(cy - h / 2), w, h];
}

/** A shape's name in its list, as the copy matches a view's own (a cap by its keys). */
function nameIn(kind: OutlineKind, item: unknown): string {
  return listedName(kind, item) ?? "";
}

/** A shape of `kind` through the map, its other fields (its mark among them) as they were. */
function mappedItem(kind: OutlineKind, item: unknown, m: FrameMap): unknown {
  switch (kind) {
    case "screen": {
      const s = item as Skin5Screen;
      return { ...structuredClone(s), rect: mappedBox(s.rect, m) };
    }
    case "cap": {
      const c = item as Skin5Cap;
      return {
        ...structuredClone(c),
        outline: mappedRing(c.outline, m),
        ...(c.hole === undefined ? {} : { hole: mappedRing(c.hole, m) }),
      };
    }
    case "light": {
      // a light's own picture lies over the picture it was made for: it stays with that one
      const { lit: _lit, ...l } = item as Skin5Light;
      return { ...structuredClone(l), outline: mappedRing(l.outline, m) };
    }
    default: {
      const k = item as Skin5Key | Skin5Move;
      return { ...structuredClone(k), outline: mappedRing(k.outline, m) };
    }
  }
}

/** The words of a list's count: `1 key`, `2 caps`. */
function countIn(kind: OutlineKind, n: number): string {
  return `${String(n)} ${kind}${n === 1 ? "" : "s"}`;
}

/** A view in words, by its look's title: `Blue's front`, `Silver's open front`. */
export function viewWords(doc: SkinDoc, ref: ViewRef): string {
  const look = doc.manifest.looks[ref.look];
  const v = viewAt(doc, ref);
  const poses = v === undefined ? [] : posesOf(v);
  const side = v === undefined ? "view" : poses.length === 0 ? v.side : `${poses.join(", ")} ${v.side}`;
  return `${look?.title ?? "the look"}'s ${side}`;
}

/** A copy's outcome: the document, its step's words and what is said; or why nothing is copied. */
export type Copied =
  { readonly doc: SkinDoc; readonly step: string; readonly said: string } | { readonly refused: string };

/** *Copy outlines from…*: the lists `lists` of the view `from` copied onto the view `to`, fitted from
 *  one frame to the other, only the shapes `to` lacks (`missing`) or replacing its own (`replace`). */
export function copyInto(
  doc: SkinDoc,
  from: ViewRef,
  to: ViewRef,
  lists: readonly OutlineKind[],
  mode: "missing" | "replace",
): Copied {
  const src = viewAt(doc, from);
  const dst = viewAt(doc, to);
  if (src === undefined || dst === undefined)
    return { refused: "Outlines are copied between the views of picture looks." };
  if (from.look === to.look && from.view === to.view)
    return { refused: "A view's outlines are copied from another view." };
  const m = frameMap(src.frame, dst.frame);
  const shown = posesOf(dst);
  let next = doc;
  const copied: string[] = [];
  const left: string[] = [];
  for (const kind of OUTLINE_KINDS) {
    if (!lists.includes(kind)) continue;
    const theirs: readonly unknown[] = SHAPE_LISTS[kind].items(src) ?? [];
    const ours: readonly unknown[] = SHAPE_LISTS[kind].items(dst) ?? [];
    const have = new Set(mode === "missing" ? ours.map((x) => nameIn(kind, x)) : []);
    const wanted = theirs.filter((x) => {
      if (kind === "move" && shown.includes(nameIn(kind, x))) {
        left.push(nameIn(kind, x));
        return false;
      }
      return !have.has(nameIn(kind, x));
    });
    if (wanted.length === 0) continue;
    const items = [...(mode === "replace" ? [] : ours), ...wanted.map((x) => mappedItem(kind, x, m))];
    next = setField(next, ["looks", to.look, "views", to.view, ...SHAPE_LISTS[kind].at], items);
    copied.push(countIn(kind, wanted.length));
  }
  const fromWords = viewWords(doc, from);
  const toWords = viewWords(doc, to);
  const moves = left.length === 1 ? "move" : "moves";
  if (copied.length === 0) {
    return left.length > 0
      ? {
          refused: `Nothing to copy: ${fromWords}'s ${moves} to ${listWords(left)} ${left.length === 1 ? "leads" : "lead"} to a pose ${toWords} shows.`,
        }
      : { refused: `${fromWords} places nothing ${toWords} lacks.` };
  }
  const stays =
    left.length === 0
      ? ""
      : ` Its ${moves} to ${listWords(left)} ${left.length === 1 ? "stays" : "stay"} out: ${left.length === 1 ? "it leads" : "they lead"} to a pose this view shows.`;
  const fitted = m.same ? "" : ", fitted from its frame to this one's";
  return {
    doc: next,
    step: `copy outlines from ${fromWords} to ${toWords}`,
    said: `${listWords(copied)} copied from ${fromWords}${fitted}: check them on this picture.${stays}`,
  };
}
