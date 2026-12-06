// SPDX-License-Identifier: MPL-2.0
// The skin editor's document on `ngfxe.skin/5`: the manifest as typed data (`@ngfxe/core`'s `Skin5…` types, generated
// from the schema) and the pictures the person added. The page edits the data and never reads, checks or writes a skin
// itself: every check, save and draft goes to the core (`docs/formats/skin.md`).
//
// Documents are immutable: an operation returns a new one sharing every object it did not change, so a history step
// costs only its change and "did this view change" is `a !== b`. A view is addressed by look and view index
// (`ViewRef`), a shape by kind and index in its list (`ShapeRef`; the frame is index 0). Points are written as given,
// with no rounding or validity check: the tools give canonical points, the drawing is `../skin/ring.ts`'s, and validity
// is the core's.

import {
  SKIN5,
  type Skin5Cap,
  type Skin5Key,
  type Skin5Light,
  type Skin5Look,
  type Skin5Move,
  type Skin5Package,
  type Skin5Point,
  type Skin5Screen,
  type Skin5View,
} from "@ngfxe/core";

import type { Pt } from "../geom";
import { hundredths, type RingPoint } from "../skin/ring";

export type { Pt };

export type PictureFormat = "jpeg" | "png" | "webp" | "svg";

/** A picture the person added, not yet in a skin: its bytes, format and size in pixels (an SVG's `viewBox`). */
export interface NewPicture {
  readonly bytes: Uint8Array;
  readonly format: PictureFormat;
  readonly size: readonly [number, number];
}

/** The document: the manifest; the new pictures, by file name; the files that are a built-in skin's pictures (a
 *  duplicate's), read-only with their provenance; and the new names that copy a skin file (sent with a save). */
export interface SkinDoc {
  readonly manifest: Skin5Package;
  readonly pictures: ReadonlyMap<string, NewPicture>;
  readonly builtin: ReadonlySet<string>;
  readonly copies: ReadonlyMap<string, string>;
}

export interface ViewRef {
  readonly look: number;
  readonly view: number;
}

export type ShapeKind = "key" | "cap" | "light" | "move" | "screen" | "hole" | "frame";

/** A shape of a view: its kind and its index in the view's list of that kind (the frame's: 0). */
export interface ShapeRef extends ViewRef {
  readonly kind: ShapeKind;
  readonly index: number;
}

/** An outline's ring: 3 to 256 points, as the manifest spells them (`../skin/ring.ts`'s `RingPoint`). */
export type Ring = readonly RingPoint[];

/** A box, `[x, y, width, height]`, in whole pixels: a screen's and the frame's. */
export type Box = readonly [number, number, number, number];

export type Outline = { readonly kind: "ring"; readonly ring: Ring } | { readonly kind: "box"; readonly box: Box };

/** The format this editor reads. */
export const SCHEMA = SKIN5.schema;

/** The most points a ring holds (the format's limit). */
export const MAX_POINTS = SKIN5.maxPoints;

/** What a placed shape is, before its outline. The frame is never placed: a view has one. */
export type ShapeTarget =
  | { readonly kind: "key"; readonly key: string }
  | { readonly kind: "cap"; readonly keys: readonly string[] }
  | { readonly kind: "light"; readonly light: string; readonly glow?: number }
  | { readonly kind: "move"; readonly to: string }
  | { readonly kind: "screen"; readonly display: string; readonly rotate?: 0 | 90 | 180 | 270 }
  | { readonly kind: "hole" };

export interface Placed {
  readonly doc: SkinDoc;
  readonly ref: ShapeRef;
}

/** Where a field is in the manifest: its keys and indices from the top (`["looks", 0, "views", 1, "frame"]`). */
export type FieldPath = readonly (string | number)[];

/** A document of `manifest`, with `pictures` new, `builtin` a built-in skin's and `copies` (none by default). */
export function docOf(
  manifest: Skin5Package,
  pictures: ReadonlyMap<string, NewPicture> = new Map(),
  builtin: ReadonlySet<string> = new Set(),
  copies: ReadonlyMap<string, string> = new Map(),
): SkinDoc {
  return { manifest, pictures, builtin, copies };
}

export function lookAt(doc: SkinDoc, index: number): Skin5Look | undefined {
  return doc.manifest.looks[index];
}

/** The view `ref` points at, where there is one (a generic or model look has none). */
export function viewAt(doc: SkinDoc, ref: ViewRef): Skin5View | undefined {
  const look = lookAt(doc, ref.look);
  return look?.kind === "picture" ? look.views[ref.view] : undefined;
}

/** Where the view `ref` is in the manifest. */
export function viewPath(ref: ViewRef): FieldPath {
  return ["looks", ref.look, "views", ref.view];
}

/** A kind of shape a view lists (the frame apart: one a view), with the type of an item of its list. */
interface Listed {
  readonly screen: Skin5Screen;
  readonly key: Skin5Key;
  readonly cap: Skin5Cap;
  readonly light: Skin5Light;
  readonly move: Skin5Move;
  readonly hole: Ring;
}

/** Each list of a view's shapes, by kind, in the structure's order: where it is in the view (a hole's in its
 *  picture's cutout), and an item's name (a cap's keys joined by `_`, as the fit list and the SVG import name it; a
 *  hole has none). */
export const SHAPE_LISTS: {
  readonly [K in keyof Listed]: {
    readonly at: readonly string[];
    readonly items: (v: Skin5View) => readonly Listed[K][] | undefined;
    readonly name: (item: Listed[K]) => string | undefined;
  };
} = {
  screen: { at: ["screens"], items: (v) => v.screens, name: (s) => s.display },
  key: { at: ["keys"], items: (v) => v.keys, name: (k) => k.key },
  cap: { at: ["caps"], items: (v) => v.caps, name: (c) => c.keys.join("_") },
  light: { at: ["lights"], items: (v) => v.lights, name: (l) => l.light },
  move: { at: ["moves"], items: (v) => v.moves, name: (m) => m.to },
  hole: { at: ["picture", "cutout", "holes"], items: (v) => v.picture.cutout?.holes, name: () => undefined },
};

/** The kinds `SHAPE_LISTS` holds, in its order. */
const LISTED = Object.keys(SHAPE_LISTS) as readonly (keyof Listed)[];

function listPath(view: ViewRef, kind: keyof Listed): FieldPath {
  return [...viewPath(view), ...SHAPE_LISTS[kind].at];
}

export function listedName(kind: keyof Listed, item: unknown): string | undefined {
  return (SHAPE_LISTS[kind].name as (item: unknown) => string | undefined)(item);
}

/** Every shape of the view `ref`, in the structure's order. */
export function shapesOf(doc: SkinDoc, ref: ViewRef): ShapeRef[] {
  const v = viewAt(doc, ref);
  if (v === undefined) return [];
  const out: ShapeRef[] = [{ look: ref.look, view: ref.view, kind: "frame", index: 0 }];
  for (const kind of LISTED) {
    (SHAPE_LISTS[kind].items(v) ?? []).forEach((_, index) => out.push({ look: ref.look, view: ref.view, kind, index }));
  }
  return out;
}

/** Whether `a` and `b` are the same shape. */
export function sameShape(a: ShapeRef, b: ShapeRef): boolean {
  return a.look === b.look && a.view === b.view && a.kind === b.kind && a.index === b.index;
}

/** Where the item of the shape `ref` is in the manifest (the frame's: the view's `frame`; a hole's: the ring itself). */
export function shapePath(ref: ShapeRef): FieldPath {
  return ref.kind === "frame" ? [...viewPath(ref), "frame"] : [...listPath(ref, ref.kind), ref.index];
}

/** The outline of the shape `ref` (a screen's and the frame's a box; a cap's its outline, or its `hole`), where it has
 *  one. */
export function outlineOf(doc: SkinDoc, ref: ShapeRef, hole?: true): Outline | undefined {
  const v = viewAt(doc, ref);
  if (v === undefined) return undefined;
  if (hole) {
    const h = ref.kind === "cap" ? v.caps?.[ref.index]?.hole : undefined;
    return h === undefined ? undefined : { kind: "ring", ring: h };
  }
  const ring = (r: Ring | undefined): Outline | undefined => (r === undefined ? undefined : { kind: "ring", ring: r });
  switch (ref.kind) {
    case "frame":
      return ref.index === 0 ? { kind: "box", box: v.frame } : undefined;
    case "screen": {
      const s = v.screens?.[ref.index];
      return s === undefined ? undefined : { kind: "box", box: s.rect };
    }
    case "key":
      return ring(v.keys?.[ref.index]?.outline);
    case "cap":
      return ring(v.caps?.[ref.index]?.outline);
    case "light":
      return ring(v.lights?.[ref.index]?.outline);
    case "move":
      return ring(v.moves?.[ref.index]?.outline);
    case "hole":
      return ring(v.picture.cutout?.holes?.[ref.index]);
  }
}

/** The phone's name of the shape `ref` (a cap's keys joined by `_`); none for the frame and a hole. */
export function nameOf(doc: SkinDoc, ref: ShapeRef): string | undefined {
  const v = viewAt(doc, ref);
  if (ref.kind === "frame" || v === undefined) return undefined;
  const item = SHAPE_LISTS[ref.kind].items(v)?.[ref.index];
  return item === undefined ? undefined : listedName(ref.kind, item);
}

export function capKeysOf(doc: SkinDoc, ref: ShapeRef): readonly string[] {
  return ref.kind === "cap" ? (viewAt(doc, ref)?.caps?.[ref.index]?.keys ?? []) : [];
}

/** The field at `at`, where there is one. */
export function fieldAt(doc: SkinDoc, at: FieldPath): unknown {
  let v: unknown = doc.manifest;
  for (const key of at) {
    if (Array.isArray(v) && typeof key === "number") v = v[key];
    else if (isObject(v) && typeof key === "string") v = v[key];
    else return undefined;
  }
  return v;
}

/** The field at `at` set to `value` (`undefined` removes it), the objects and lists on its way copied; the same
 *  document where nothing changes. */
export function setField(doc: SkinDoc, at: FieldPath, value: unknown): SkinDoc {
  const m = setIn(doc.manifest, at, value, "the manifest");
  return m === doc.manifest ? doc : { ...doc, manifest: m as Skin5Package };
}

function isObject(v: unknown): v is Readonly<Record<string, unknown>> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

/** `value` set at `path` in `at` (`setField`): each object and list on the way copied; `where` names `at` in the
 *  error for a path that does not fit. */
function setIn(at: unknown, path: FieldPath, value: unknown, where: string): unknown {
  const [key, ...rest] = path;
  if (key === undefined) return value;
  const removing = value === undefined && rest.length === 0;
  if (typeof key === "number") {
    if (at !== undefined && !Array.isArray(at)) {
      throw new Error(
        isObject(at)
          ? `${where} is an object: its fields go by their names, not ${String(key)}`
          : `${where} is not a list: it has no item ${String(key)}`,
      );
    }
    const list: readonly unknown[] = at ?? [];
    if (key > list.length || (key === list.length && removing)) {
      if (removing) return at;
      throw new Error(`${where} has ${String(list.length)} item(s): ${String(key)} is past its end`);
    }
    if (removing) return list.filter((_, i) => i !== key);
    const next = setIn(list[key], rest, value, `${where}[${String(key)}]`);
    if (next === list[key] && (key < list.length || next === undefined)) return at;
    const copy = [...list];
    copy[key] = next;
    return copy;
  }
  if (Array.isArray(at)) throw new Error(`${where} is a list: its items go by their index, not "${key}"`);
  if (at !== undefined && !isObject(at)) throw new Error(`${where} is not an object: it has no field "${key}"`);
  const obj = at ?? {};
  if (removing) {
    if (!(key in obj)) return at;
    const { [key]: _gone, ...kept } = obj;
    return kept;
  }
  const old = obj[key];
  const next = setIn(old, rest, value, `${where}.${key}`);
  if (next === old && (key in obj || next === undefined)) return at;
  if (next === undefined) {
    const { [key]: _gone, ...kept } = obj;
    return kept;
  }
  return { ...obj, [key]: next };
}

function noShape(ref: ShapeRef): string {
  return `the view has no ${ref.kind} ${String(ref.index)}`;
}

function boxed(kind: ShapeKind): boolean {
  return kind === "screen" || kind === "frame";
}

/** The outline `o` refused for the shape `ref` (or its cap's hole), in words; null where it may take it. */
function refusal(ref: ShapeRef, o: Outline, hole: boolean): string | null {
  if (hole && ref.kind !== "cap") return "only a cap has a hole";
  if (boxed(ref.kind) && !hole) return o.kind === "box" ? null : `a ${ref.kind} is a box`;
  if (o.kind !== "ring") return `a ${hole ? "cap's hole" : ref.kind}'s outline is a ring of points`;
  if (o.ring.length > MAX_POINTS) {
    return `an outline holds ${String(MAX_POINTS)} points at most: this one has ${String(o.ring.length)}`;
  }
  return null;
}

/** Whether two outlines are the same: the same form, the same numbers, the same spelling. */
function sameOutline(a: Outline | undefined, b: Outline): boolean {
  return a !== undefined && JSON.stringify(a) === JSON.stringify(b);
}

/** The shape `ref` (or its cap's `hole`) given the outline `o` as written; the same document where it has it
 *  already. Throws, in words, where the view lacks the shape or the outline does not fit its kind or holds more than
 *  [`MAX_POINTS`] points. */
export function withOutline(doc: SkinDoc, ref: ShapeRef, o: Outline, hole?: true): SkinDoc {
  const why = refusal(ref, o, hole === true);
  if (why !== null) throw new Error(why);
  const old = outlineOf(doc, ref);
  if (old === undefined) throw new Error(noShape(ref));
  if (sameOutline(hole ? outlineOf(doc, ref, true) : old, o)) return doc;
  const at = shapePath(ref);
  if (o.kind === "box") return setField(doc, ref.kind === "frame" ? at : [...at, "rect"], [...o.box]);
  if (ref.kind === "hole") return setField(doc, at, [...o.ring]);
  return setField(doc, [...at, hole ? "hole" : "outline"], [...o.ring]);
}

/** The shapes `refs` deleted, each once however often it is named (highest index first, so the indices still to go
 *  hold); a list left empty is removed with them. The frame is never deleted: a view keeps its frame. */
export function withoutShapes(doc: SkinDoc, refs: readonly ShapeRef[]): SkinDoc {
  if (refs.some((r) => r.kind === "frame")) throw new Error("a view keeps its frame");
  const each: ShapeRef[] = [];
  for (const r of refs) if (!each.some((e) => sameShape(e, r))) each.push(r);
  for (const r of each) if (outlineOf(doc, r) === undefined) throw new Error(noShape(r));
  each.sort((a, b) => b.index - a.index);
  let d = doc;
  for (const r of each) d = setField(d, shapePath(r), undefined);
  for (const r of each) {
    if (r.kind === "frame") continue;
    const at = listPath(r, r.kind);
    const list = fieldAt(d, at);
    if (Array.isArray(list) && list.length === 0) d = setField(d, at, undefined);
  }
  return d;
}

/** The shape `ref` deleted (`withoutShapes`). */
export function withoutShape(doc: SkinDoc, ref: ShapeRef): SkinDoc {
  return withoutShapes(doc, [ref]);
}

/** The manifest's item of a placed shape: its name, short fields, then its outline, in the canonical writer's order. */
function itemOf(target: ShapeTarget, o: Outline): unknown {
  const ring = (): Skin5Point[] => {
    if (o.kind !== "ring") throw new Error(`a ${target.kind}'s outline is a ring of points`);
    if (o.ring.length > MAX_POINTS) {
      throw new Error(`an outline holds ${String(MAX_POINTS)} points at most: this one has ${String(o.ring.length)}`);
    }
    // a ring point is the manifest's point, read-only: the copy is the manifest's to hold
    return [...o.ring] as Skin5Point[];
  };
  switch (target.kind) {
    case "key":
      return { key: target.key, outline: ring() } satisfies Skin5Key;
    case "cap":
      return { keys: [...target.keys], outline: ring() } satisfies Skin5Cap;
    case "light":
      return {
        light: target.light,
        ...(target.glow === undefined || target.glow === 8 ? {} : { glow: target.glow }),
        outline: ring(),
      } satisfies Skin5Light;
    case "move":
      return { to: target.to, outline: ring() } satisfies Skin5Move;
    case "screen": {
      if (o.kind !== "box") throw new Error("a screen is a box");
      const [x, y, w, h] = o.box;
      return {
        display: target.display,
        rect: [x, y, w, h],
        ...(target.rotate === undefined || target.rotate === 0 ? {} : { rotate: target.rotate }),
      } satisfies Skin5Screen;
    }
    case "hole":
      return ring();
  }
}

/** The shape `target` placed with the outline `o`, at the end of its kind's list. */
export function placedShape(doc: SkinDoc, view: ViewRef, target: ShapeTarget, o: Outline): Placed {
  if (viewAt(doc, view) === undefined) {
    throw new Error(`the look ${String(view.look)} has no view ${String(view.view)}`);
  }
  const item = itemOf(target, o);
  const at = listPath(view, target.kind);
  const list = fieldAt(doc, at);
  const index = Array.isArray(list) ? list.length : 0;
  return {
    doc: setField(doc, [...at, index], item),
    ref: { look: view.look, view: view.view, kind: target.kind, index },
  };
}

/** A number in pixels rounded to whole hundredths, as the format holds it (`../skin/ring.ts`'s rule; never `-0`). */
export function inHundredths(x: number): number {
  return hundredths(x) / 100;
}

const MAX_BOX = 65_535;

/** A box's coordinate, a whole pixel within its range. */
const whole = (v: number) => Math.min(MAX_BOX, Math.max(0, Math.round(v)));

/** A ring's point moved by `by` pixels (its handles are offsets and come with it), in hundredths. */
function movedPoint(p: RingPoint, by: Pt): RingPoint {
  const to = (q: readonly [number, number]): [number, number] => [
    inHundredths(q[0] + by[0]),
    inHundredths(q[1] + by[1]),
  ];
  if (!Array.isArray(p)) {
    const c = p as Exclude<RingPoint, readonly number[]>;
    return { ...c, at: to(c.at) };
  }
  const at = to([p[0], p[1]]);
  return p.length === 3 ? [at[0], at[1], p[2]] : at;
}

/** An outline moved by `by`: a ring in hundredths, a box by whole pixels kept within 0 to 65535. */
function movedOutline(o: Outline, by: Pt): Outline {
  if (o.kind === "ring") return { kind: "ring", ring: o.ring.map((p) => movedPoint(p, by)) };
  const [x, y, w, h] = o.box;
  const dx = Math.min(MAX_BOX - (x + w), Math.max(-x, Math.round(by[0])));
  const dy = Math.min(MAX_BOX - (y + h), Math.max(-y, Math.round(by[1])));
  return { kind: "box", box: [whole(x + dx), whole(y + dy), w, h] };
}

/** The shapes `refs` moved by `by`, each once (a cap with its hole, a box within range). Turning and scaling are the
 *  tools' (through `withOutline`). */
export function movedShapes(doc: SkinDoc, refs: readonly ShapeRef[], by: Pt): SkinDoc {
  let d = doc;
  const done: ShapeRef[] = [];
  for (const ref of refs) {
    if (done.some((r) => sameShape(r, ref))) continue;
    done.push(ref);
    const o = outlineOf(d, ref);
    if (o === undefined) throw new Error(noShape(ref));
    d = withOutline(d, ref, movedOutline(o, by));
    const hole = ref.kind === "cap" ? outlineOf(d, ref, true) : undefined;
    if (hole !== undefined) d = withOutline(d, ref, movedOutline(hole, by), true);
  }
  return d;
}

/** A ring's point's position. */
function atOf(p: RingPoint): Pt {
  return Array.isArray(p) ? [p[0], p[1]] : (p as Exclude<RingPoint, readonly number[]>).at;
}

/** A ring's points' own extent, `[x, y, width, height]` (a curve may bow past it; handles not counted). */
export function ringBox(ring: Ring): Box {
  if (ring.length === 0) return [0, 0, 0, 0];
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const p of ring) {
    const [x, y] = atOf(p);
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  return [x0, y0, inHundredths(x1 - x0), inHundredths(y1 - y0)];
}

/** A ring set into the box `to` from its points' own (`ringBox`): its positions moved and stretched there, each handle
 *  stretched with them, a rounded corner's radius as it was; in hundredths. Refused, in words, where the ring has no
 *  width or no height to stretch and `to` asks one. */
export function ringInBox(ring: Ring, to: Box): Ring | { readonly refused: string } {
  const [x, y, w, h] = ringBox(ring);
  if ((w === 0 && to[2] !== w) || (h === 0 && to[3] !== h)) {
    return { refused: "Its points are in a line: nothing to stretch." };
  }
  const fx = w === 0 ? 1 : to[2] / w;
  const fy = h === 0 ? 1 : to[3] / h;
  const pos = (q: Pt): [number, number] => [
    inHundredths(to[0] + (q[0] - x) * fx),
    inHundredths(to[1] + (q[1] - y) * fy),
  ];
  const off = (q: Pt): [number, number] => [inHundredths(q[0] * fx), inHundredths(q[1] * fy)];
  return ring.map((p): RingPoint => {
    if (Array.isArray(p)) {
      const at = pos([p[0], p[1]]);
      return p.length === 3 ? [at[0], at[1], p[2]] : at;
    }
    const c = p as Exclude<RingPoint, readonly number[]>;
    return {
      ...c,
      at: pos(c.at),
      ...(c.in === undefined ? {} : { in: off(c.in) }),
      ...(c.out === undefined ? {} : { out: off(c.out) }),
    };
  });
}
