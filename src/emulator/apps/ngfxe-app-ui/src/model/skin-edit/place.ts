// SPDX-License-Identifier: MPL-2.0
// Placing: *Place* on an unplaced row gives its target (`./document.ts`'s `ShapeTarget`) and the view's other unplaced
// rows, those after it first; each shape drawn moves the chain on to the next row the view still lacks (a partner the
// mirror drew is passed over) until none is left. `expectedBox` says where a row's shape is expected: a key's partner's
// mirror image, else its place in the keypad's grid, else (redrawing) its shape as it is.

import { axisMirror, type Axis } from "./axis";
import {
  nameOf,
  outlineOf,
  shapesOf,
  type Pt,
  type ShapeRef,
  type ShapeTarget,
  type SkinDoc,
  type ViewRef,
} from "./document";
import { extentOf, type Extent } from "./geom";
import { partner } from "./pairs";
import type { ToolId } from "./tools/tool";

/** The tools that draw what is placed (`ToolCtx.target`): the pen and the boxes, and a display's screen tool. */
export const DRAWING_TOOLS: ReadonlySet<ToolId> = new Set<ToolId>(["pen", "rect", "rounded", "ellipse", "screen"]);

/** A row placed: what is drawn for it, and its name as the checklist says it. */
export interface PlaceItem {
  readonly target: ShapeTarget;
  readonly name: string;
}

/** Placing under way: the row placed now and the rows after it; `redraw`, the shape the row's outline is redrawn
 *  into (keeping its place in its list). */
export interface Placing extends PlaceItem {
  readonly chain: readonly PlaceItem[];
  readonly redraw?: ShapeRef;
}

/** A target's face name, as `./document.ts`'s `nameOf` names a shape of its kind (a cap: its keys joined by `_`); none
 *  for a hole. */
function targetName(t: ShapeTarget): string | undefined {
  switch (t.kind) {
    case "key":
      return t.key;
    case "cap":
      return t.keys.join("_");
    case "light":
      return t.light;
    case "move":
      return t.to;
    case "screen":
      return t.display;
    case "hole":
      return undefined;
  }
}

/** Whether the view `view` places the row `item`: a shape of its kind and its face name there. */
export function placedOn(doc: SkinDoc, view: ViewRef, item: PlaceItem): boolean {
  const t = item.target;
  const name = targetName(t);
  if (name === undefined) return false;
  return shapesOf(doc, view).some((r) => r.kind === t.kind && nameOf(doc, r) === name);
}

/** The tool a row is placed with: a display's screen tool (a box of its display's shape), every other shape's pen. */
export function placingTool(t: ShapeTarget): ToolId {
  return t.kind === "screen" ? "screen" : "pen";
}

/** Placing the row `at` of the unplaced rows `rows`: it, then the rows after it and before it; none where there is
 *  no such row. */
export function placingFrom(rows: readonly PlaceItem[], at: number): Placing | null {
  const item = rows[at];
  if (item === undefined) return null;
  return { ...item, chain: [...rows.slice(at + 1), ...rows.slice(0, at)] };
}

/** The chain on from a shape drawn: the next row the view still lacks on `doc`, the rest after it; none where none
 *  is left. */
export function nextPlacing(doc: SkinDoc, view: ViewRef, placing: Placing): Placing | null {
  const [next, ...more] = placing.chain.filter((c) => !placedOn(doc, view, c));
  return next === undefined ? null : { ...next, chain: more };
}

/** Each key of the keypad by its row and its column, as a phone's keypad lays them out. */
const KEYPAD: Readonly<Record<string, readonly [number, number]>> = {
  "1": [0, 0],
  "2": [0, 1],
  "3": [0, 2],
  "4": [1, 0],
  "5": [1, 1],
  "6": [1, 2],
  "7": [2, 0],
  "8": [2, 1],
  "9": [2, 2],
  "*": [3, 0],
  "0": [3, 1],
  "#": [3, 2],
};

/** The solution of the 3×3 system `m x = b` (none where `m` is singular). */
function solve3(m: readonly (readonly number[])[], b: readonly number[]): [number, number, number] | undefined {
  const a = m.map((row, i) => [...row, b[i] ?? 0]);
  for (let c = 0; c < 3; c++) {
    let p = c;
    for (let r = c + 1; r < 3; r++) if (Math.abs(a[r]?.[c] ?? 0) > Math.abs(a[p]?.[c] ?? 0)) p = r;
    const pivot = a[p];
    if (pivot === undefined || Math.abs(pivot[c] ?? 0) < 1e-9) return undefined;
    [a[c], a[p]] = [pivot, a[c] ?? pivot];
    for (let r = 0; r < 3; r++) {
      if (r === c) continue;
      const f = (a[r]?.[c] ?? 0) / (pivot[c] ?? 1);
      a[r] = (a[r] ?? []).map((v, k) => v - f * (pivot[k] ?? 0));
    }
  }
  return [0, 1, 2].map((i) => (a[i]?.[3] ?? 0) / (a[i]?.[i] ?? 1)) as [number, number, number];
}

/** Where keypad key `key` is expected: the placed keypad keys laid out as `origin + column × across + row × down`
 *  (least squares, each axis alone), its size the median of theirs; none where fewer than three make a grid. */
export function keypadBox(doc: SkinDoc, view: ViewRef, key: string): Extent | undefined {
  const at = KEYPAD[key];
  if (at === undefined) return undefined;
  const placed = shapesOf(doc, view).flatMap((r) => {
    if (r.kind !== "key") return [];
    const name = nameOf(doc, r);
    const grid = name === undefined || name === key ? undefined : KEYPAD[name];
    const o = outlineOf(doc, r);
    if (grid === undefined || o === undefined) return [];
    const [x0, y0, x1, y1] = extentOf(o);
    return [{ grid, mid: [(x0 + x1) / 2, (y0 + y1) / 2] as const, size: [x1 - x0, y1 - y0] as const }];
  });
  if (placed.length < 3) return undefined;
  // the normal equations of `mid = origin + column × across + row × down`, for x and for y
  const rows = placed.map(({ grid }) => [1, grid[1], grid[0]] as const);
  const sum = (f: (r: readonly [number, number, number], i: number) => number) =>
    rows.reduce((s, r, i) => s + f(r, i), 0);
  const m = [0, 1, 2].map((i) => [0, 1, 2].map((j) => sum((r) => r[i as 0] * r[j as 0])));
  const bx = [0, 1, 2].map((i) => sum((r, k) => r[i as 0] * (placed[k]?.mid[0] ?? 0)));
  const by = [0, 1, 2].map((i) => sum((r, k) => r[i as 0] * (placed[k]?.mid[1] ?? 0)));
  const sx = solve3(m, bx);
  const sy = solve3(m, by);
  if (sx === undefined || sy === undefined) return undefined;
  const middle = (xs: number[]) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)] ?? 0;
  const w = middle(placed.map((p) => p.size[0]));
  const h = middle(placed.map((p) => p.size[1]));
  const cx = sx[0] + at[1] * sx[1] + at[0] * sx[2];
  const cy = sy[0] + at[1] * sy[1] + at[0] * sy[2];
  return [cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2];
}

/** Where `placing`'s row is expected, `[x0, y0, x1, y1]`: a redrawn row's extent; a key whose partner is placed, the
 *  partner's image across `axis`; a keypad key, its grid place (`keypadBox`); none otherwise. */
export function expectedBox(doc: SkinDoc, view: ViewRef, placing: Placing, axis: Axis): Extent | undefined {
  if (placing.redraw !== undefined) {
    const o = outlineOf(doc, placing.redraw);
    return o === undefined ? undefined : extentOf(o);
  }
  const t = placing.target;
  if (t.kind !== "key") return undefined;
  const other = partner(t.key);
  const ref =
    other === undefined || other === t.key
      ? undefined
      : shapesOf(doc, view).find((r) => r.kind === "key" && nameOf(doc, r) === other);
  const o = ref === undefined ? undefined : outlineOf(doc, ref);
  // no partner placed: the keypad's grid says, for a key of the keypad
  if (o === undefined) return keypadBox(doc, view, t.key);
  const [x0, y0, x1, y1] = extentOf(o);
  const at = (p: Pt): Pt => axisMirror(axis, p);
  const corners: Pt[] = [at([x0, y0]), at([x1, y0]), at([x1, y1]), at([x0, y1])];
  const xs = corners.map((p) => p[0]);
  const ys = corners.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}
