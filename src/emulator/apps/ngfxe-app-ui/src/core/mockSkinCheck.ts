// SPDX-License-Identifier: MPL-2.0
// The demo core's answer to a skin check (`Core.skinCheck`), `ngfxe.skin/5`. The demo checks no skin (a real core
// reads, checks and fits one with `ngfxe_skin::v5`), but the editor needs findings to show, so it gives a few of the
// core's findings in the core's words: a manifest of another schema refused, as the reader refuses it; a key whose
// outline leaves its view's frame (an error on the key, measured on the ring's drawing, `./mockOutlines.ts`); and the
// fit's note on the phone's keys a look places in no view, with those keys (the menu offers them). A text that is no
// manifest is the one error, as the core's reader says. Given the demo board's face, each picture view's rows against
// it, as the core gives them: its displays, keys by name, lights by group (a light placed alone its own row; the
// display's needs none), its poses where it has several, then each name the view places that the face lacks.

import {
  posesOf,
  SKIN5,
  viewKey,
  type Skin5Package,
  type Skin5View,
  type SkinChecked,
  type SkinFaceRow,
  type SkinFinding,
  type SkinViewRows,
} from "@ngfxe/core";

import { notJson } from "../shared/lib/text";
import { faceOutline } from "./mockOutlines";

/** A face as the demo's check fits a view to it: its product, its displays, its keys, its lights with their groups (a
 *  light alone its own group), its poses (none: a phone of one pose). */
export interface DemoFace {
  product: string;
  displays: readonly string[];
  keys: readonly { name: string; function?: string }[];
  lights: readonly { id: string; group: string | null }[];
  poses?: readonly string[];
}

/** The schema this ngfxe reads. */
const SCHEMA = SKIN5.schema;

/** Whether a ring's drawing lies within the box `[x, y, w, h]`: its chord ring's whole-pixel bounds (the crate's
 *  `bounds`). A ring that draws nothing is not measured. */
function inside(frame: readonly number[], outline: Parameters<typeof faceOutline>[0]): boolean {
  const ring = faceOutline(outline).chords;
  if (ring.length === 0) return true;
  const xs = ring.map((p) => p[0]);
  const ys = ring.map((p) => p[1]);
  const [x0, y0, x1, y1] = [
    Math.floor(Math.min(...xs)),
    Math.floor(Math.min(...ys)),
    Math.ceil(Math.max(...xs)),
    Math.ceil(Math.max(...ys)),
  ];
  const [left = 0, top = 0, width = 0, height = 0] = frame;
  return x0 >= left && y0 >= top && x1 <= left + width && y1 <= top + height;
}

/** A row of `kind` and `name`, its state by how many shapes place it. */
function row(kind: SkinFaceRow["kind"], name: string, fn: string | null, shapes: number[]): SkinFaceRow {
  const state = shapes.length === 0 ? "unplaced" : shapes.length === 1 ? "placed" : "twice";
  return { kind, name, function: fn, state, shapes };
}

/** The indices of `items` that `f` holds for. */
function indices<T>(items: readonly T[], f: (x: T) => boolean): number[] {
  return items.flatMap((x, i) => (f(x) ? [i] : []));
}

/** A row each of the names `named` gives where the face lacks them, with the shapes that place each. */
function foreign(kind: SkinFaceRow["kind"], named: readonly (string | null)[]): SkinFaceRow[] {
  const out: SkinFaceRow[] = [];
  named.forEach((name, i) => {
    if (name === null) return;
    const r = out.find((x) => x.name === name);
    if (r === undefined) out.push({ kind, name, function: null, state: "not_on_phone", shapes: [i] });
    else r.shapes.push(i);
  });
  return out;
}

/** A view's rows against `face`. */
function rowsOf(v: Skin5View, face: DemoFace): SkinFaceRow[] {
  const screens = (v.screens ?? []).map((s) => s.display);
  const keys = (v.keys ?? []).map((k) => k.key);
  const placed = keys.map((k) => face.keys.findIndex((x) => x.name === k));
  const lights = (v.lights ?? []).map((l) => l.light);
  const shown = posesOf(v);
  const poses = face.poses ?? [];
  return [
    ...face.displays.map((d) =>
      row(
        "display",
        d,
        null,
        indices(screens, (s) => s === d),
      ),
    ),
    ...foreign(
      "display",
      screens.map((s) => (face.displays.includes(s) ? null : s)),
    ),
    ...face.keys.map((k, i) =>
      row(
        "key",
        k.name,
        k.function ?? null,
        indices(placed, (p) => p === i),
      ),
    ),
    ...foreign(
      "key",
      keys.map((k, i) => (placed[i] === -1 ? k : null)),
    ),
    ...face.lights.flatMap((l) => {
      const shapes = indices(lights, (x) => x === l.id);
      return l.id === "display" || (l.group !== null && shapes.length === 0) ? [] : [row("light", l.id, null, shapes)];
    }),
    ...foreign(
      "light",
      lights.map((x) => (face.lights.some((l) => l.id === x) ? null : x)),
    ),
    // a phone of several poses: each pose a row, placed where the view shows it
    ...(poses.length > 1
      ? poses.map((p): SkinFaceRow => {
          const on = shown.includes(p);
          return { kind: "pose", name: p, function: null, state: on ? "placed" : "unplaced", shapes: [] };
        })
      : []),
    // a pose the view names that the phone has not
    ...shown
      .filter((p) => !poses.includes(p))
      .map((p): SkinFaceRow => ({ kind: "pose", name: p, function: null, state: "not_on_phone", shapes: [] })),
  ];
}

/** The manifest's text as the demo checks it, the rows' board `board` where one is asked for, its rows
 *  against `face` where one is given. */
export function checkDemoSkin(text: string, board?: string, face?: DemoFace): SkinChecked {
  let m: Skin5Package;
  try {
    m = JSON.parse(text) as Skin5Package;
  } catch (e) {
    const words = notJson("skin.json", e);
    return { findings: [{ words, error: true }], board: null, views: [] };
  }
  const schema = (m as { schema?: unknown }).schema;
  if (schema !== SCHEMA) {
    const words =
      typeof schema === "string" && /^ngfxe\.skin\/[1-4]$/.test(schema)
        ? `made for an older ngfxe (\`${schema}\`). This version reads \`${SCHEMA}\` only.`
        : `skin.json names the schema \`${String(schema)}\`. This version reads \`${SCHEMA}\` only.`;
    return { findings: [{ words, error: true, field: "schema" }], board: null, views: [] };
  }
  const errors: SkinFinding[] = [];
  const notes: SkinFinding[] = [];
  const views: SkinViewRows[] = [];
  m.looks.forEach((l, skin) => {
    if (l.kind !== "picture") return;
    const placed = new Set<string>();
    l.views.forEach((v, view) => {
      if (face !== undefined) views.push({ skin, view, rows: rowsOf(v, face) });
      const at = `look \`${l.id}\`, view \`${viewKey(v)}\`: `;
      (v.keys ?? []).forEach((k, index) => {
        placed.add(k.key);
        if (inside(v.frame, k.outline)) return;
        errors.push({
          words: `${at}the key \`${k.key}\` leaves the frame`,
          error: true,
          skin,
          view,
          shape: { kind: "key", index },
        });
      });
    });
    // what no view places: said, as the fit says it, with the keys it is about for the editor to word
    const loose = (face?.keys ?? []).map((k) => k.name).filter((k) => !placed.has(k));
    if (face !== undefined && loose.length > 0) {
      const one = loose.length === 1;
      const last = loose.at(-1) ?? "";
      const keys = one ? `key ${last}` : `keys ${loose.slice(0, -1).join(", ")} and ${last}`;
      const name = l.title.trim() === "" ? l.id : l.title;
      notes.push({
        words: `${name} has no place for the ${keys}. The phone's menu still offers ${one ? "it" : "them"}.`,
        error: false,
        skin,
        about: { kind: "keys", names: loose },
      });
    }
  });
  return { findings: [...errors, ...notes], board: board ?? null, views };
}
