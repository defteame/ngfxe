// SPDX-License-Identifier: MPL-2.0
// The structure's rows for a view: once the core has checked the skin, the phone's face as the core fits the view to it
// (`faceChecklistOf`), each name placed, not placed, placed twice or not on this phone; until then, the skin's own
// names (`checklistOf`). Caps, which a face does not list, are the skin's either way. On a phone with several poses
// each unshown pose is a row of the moves leading to it. A missing row says what *Place* draws (`place`); a row placed
// once what *Redraw* draws (`redraw`).

import type { SkinChecked, SkinFaceRow, SkinRowKind } from "@ngfxe/core";

import {
  shapesOf,
  viewAt,
  type ShapeKind,
  type ShapeRef,
  type ShapeTarget,
  type SkinDoc,
  type ViewRef,
} from "../../model/skin-edit/document";

/** The frame's row (always placed): it selects the frame, which the canvas takes only by its border. */
export function frameRow(ref: ViewRef): Row {
  return { ref: { ...ref, kind: "frame", index: 0 }, name: "the frame", state: "placed" };
}

/** A row's state on its view. */
export type RowState = "placed" | "placed twice";

/** A row of the checklist: the shape it selects, its name, its state. */
export interface Row {
  ref: ShapeRef;
  name: string;
  /** What the name is, where it is not the thing's own name: a key's function, a cap's keys. */
  note?: "function" | "keys";
  state: RowState;
}

/** A group of rows, by what they are. */
export interface Group {
  kind: Exclude<ShapeKind, "frame" | "hole">;
  rows: Row[];
}

/** The groups in the list's order. */
const GROUPS: readonly Group["kind"][] = ["screen", "key", "cap", "light", "move"];

/** The view `ref`'s rows: its groups in order, empty groups dropped except the keys'. */
export function checklistOf(doc: SkinDoc, ref: ViewRef): Group[] {
  const v = viewAt(doc, ref);
  if (v === undefined) return [];
  const named = (r: ShapeRef): Omit<Row, "state"> => {
    switch (r.kind) {
      case "screen":
        return { ref: r, name: v.screens?.[r.index]?.display ?? "" };
      case "key":
        return { ref: r, name: v.keys?.[r.index]?.key ?? "" };
      case "cap":
        return { ref: r, name: (v.caps?.[r.index]?.keys ?? []).join(", "), note: "keys" };
      case "light":
        return { ref: r, name: v.lights?.[r.index]?.light ?? "" };
      default:
        return { ref: r, name: `to ${v.moves?.[r.index]?.to ?? ""}` };
    }
  };
  const refs = shapesOf(doc, ref);
  return GROUPS.map((kind) => {
    const rows = refs.filter((r) => r.kind === kind).map(named);
    return {
      kind,
      rows: rows.map((r) => ({
        ...r,
        state: rows.filter((o) => o.name === r.name).length > 1 ? ("placed twice" as const) : ("placed" as const),
      })),
    };
  }).filter((g) => g.kind === "key" || g.rows.length > 0);
}

/** A row as a screen reader says it (`5, placed`; `power, a function, placed`). */
export function rowWords(r: Row): string {
  const note = r.note === "function" ? "a function" : r.note === "keys" ? "a cap" : null;
  return [r.name, note, r.state].filter((w) => w !== null).join(", ");
}

/** A face's row's state: the core's, or a move's to a pose the view itself shows (`shown`). */
export type FaceState = SkinFaceRow["state"] | "shown";

/** A face's row's state in words. */
const FACE_STATE: Readonly<Record<FaceState, string>> = {
  placed: "placed",
  unplaced: "not placed",
  twice: "placed twice",
  not_on_phone: "not on this phone",
  shown: "a pose this view shows",
};

/** A row of the face's rows: the shapes it selects, its name, its function, its state, and what *Place* or *Redraw*
 *  draws. */
export interface FaceRow {
  refs: ShapeRef[];
  name: string;
  function: string | null;
  state: FaceState;
  place?: ShapeTarget;
  redraw?: ShapeTarget;
}

/** A group of the face's rows, by what they are (the moves: by the pose they lead to). */
export interface FaceGroup {
  kind: SkinRowKind | "move";
  rows: FaceRow[];
}

/** A face's group's count in words: its rows the view places of those the phone has (`20 of 27`). */
export function placedCount(rows: readonly Pick<FaceRow, "state">[]): string {
  const ofPhone = rows.filter((r) => r.state !== "not_on_phone");
  return `${String(ofPhone.filter((r) => r.state !== "unplaced").length)} of ${String(ofPhone.length)}`;
}

/** What *Place* draws for a row of the face's the view leaves out, by its kind and name. */
function targetOf(kind: SkinRowKind | "move", name: string): ShapeTarget | undefined {
  switch (kind) {
    case "display":
      return { kind: "screen", display: name };
    case "key":
      return { kind: "key", key: name };
    case "light":
      return { kind: "light", light: name };
    case "move":
      return { kind: "move", to: name };
    case "pose":
      return undefined;
  }
}

/** The names of a kind the view places now. */
function liveOf(live: LiveNames, kind: ShapeKind): readonly string[] | undefined {
  return kind === "screen" || kind === "key" || kind === "light" || kind === "move" ? live[kind] : undefined;
}

/** A state by how many shapes place a name. */
const byCount = (n: number): FaceState => (n === 0 ? "unplaced" : n === 1 ? "placed" : "twice");

/** The face's groups in the list's order, and the shapes their rows select (a pose's: none). */
const FACE_GROUPS: readonly { kind: SkinRowKind | "move"; shape: ShapeKind | null }[] = [
  { kind: "display", shape: "screen" },
  { kind: "key", shape: "key" },
  { kind: "light", shape: "light" },
  { kind: "move", shape: "move" },
  { kind: "pose", shape: null },
];

/** The names a view places now, by kind, read from the document as it is (the check answers a moment after an edit,
 *  and a deleted shape shifts the later indices). */
export interface LiveNames {
  readonly screen: readonly string[];
  readonly key: readonly string[];
  readonly light: readonly string[];
  readonly move: readonly string[];
}

/** The names the view `ref` places now (`LiveNames`). */
export function liveNamesOf(doc: SkinDoc, ref: ViewRef): LiveNames {
  const v = viewAt(doc, ref);
  return {
    screen: (v?.screens ?? []).map((s) => s.display),
    key: (v?.keys ?? []).map((k) => k.key),
    light: (v?.lights ?? []).map((l) => l.light),
    move: (v?.moves ?? []).map((m) => m.to),
  };
}

/** The view `ref`'s rows against the face the core fitted it to; null where the check gave none. `live`: the names
 *  placed now, which decide what a row selects and whether it is placed. */
export function faceChecklistOf(checked: SkinChecked | null, ref: ViewRef, live?: LiveNames): FaceGroup[] | null {
  const movesTo = live?.move ?? [];
  const v = checked?.views.find((x) => x.skin === ref.look && x.view === ref.view);
  if (v === undefined) return null;
  const poses = v.rows.filter((r) => r.kind === "pose");
  // a pose the view does not show: the row of the moves that lead there
  const away = poses.filter((p) => p.state === "unplaced").map((p) => p.name);
  const movesOf = (to: string) => movesTo.flatMap((m, index) => (m === to ? [index] : []));
  const moves: SkinFaceRow[] = [
    ...away.map((to): SkinFaceRow => ({
      kind: "pose",
      name: to,
      function: null,
      state: "unplaced",
      shapes: movesOf(to),
    })),
    // a move to a pose the view shows, or to one the phone lacks: its fault, a row of its own
    ...[...new Set(movesTo)]
      .filter((to) => !away.includes(to))
      .map((to): SkinFaceRow => ({
        kind: "pose",
        name: to,
        function: null,
        state: "not_on_phone",
        shapes: movesOf(to),
      })),
  ];
  const shows = (to: string) => poses.some((p) => p.name === to && p.state === "placed");
  return FACE_GROUPS.map(({ kind, shape }) => {
    const rows =
      kind === "move"
        ? moves.map((r): FaceRow => {
            const state = away.includes(r.name) ? byCount(r.shapes.length) : shows(r.name) ? "shown" : r.state;
            const place = state === "unplaced" ? targetOf("move", r.name) : undefined;
            const redraw = state === "placed" ? targetOf("move", r.name) : undefined;
            return {
              refs: r.shapes.map((index) => ({ ...ref, kind: "move", index })),
              name: `to ${r.name}`,
              function: null,
              state,
              ...(place === undefined ? {} : { place }),
              ...(redraw === undefined ? {} : { redraw }),
            };
          })
        : v.rows
            // the poses: only a pose the view names that the phone lacks (the others are the moves' rows)
            .filter((r) => r.kind === kind && (kind !== "pose" || r.state === "not_on_phone"))
            .map((r): FaceRow => {
              const names = live === undefined || shape === null ? undefined : liveOf(live, shape);
              const shapes =
                names === undefined ? r.shapes : names.flatMap((n, index) => (n === r.name ? [index] : []));
              const state: FaceState =
                names === undefined || r.state === "not_on_phone" ? r.state : byCount(shapes.length);
              const place = state === "unplaced" ? targetOf(kind, r.name) : undefined;
              const redraw = state === "placed" ? targetOf(kind, r.name) : undefined;
              return {
                refs: shape === null ? [] : shapes.map((index) => ({ ...ref, kind: shape, index })),
                name: r.name,
                function: r.function ?? null,
                state,
                ...(place === undefined ? {} : { place }),
                ...(redraw === undefined ? {} : { redraw }),
              };
            });
    return { kind, rows };
  }).filter((g) => g.kind === "key" || g.rows.length > 0);
}

/** A face's row as a screen reader says it (`5, placed`; `end, power, placed`; `x, not on this phone`). */
export function faceRowWords(r: FaceRow): string {
  return [r.name, r.function, FACE_STATE[r.state]].filter((w) => w !== null).join(", ");
}

export function faceStateWords(r: FaceRow): string {
  return FACE_STATE[r.state];
}
