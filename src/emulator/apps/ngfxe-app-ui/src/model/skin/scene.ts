// SPDX-License-Identifier: MPL-2.0
// The scene: what the stage shows, a row of items (each one device in one view of one skin) as a presenter lays them
// out (`./presenter.ts`), CSS pixels from the scene's corner. The rest of the page reads only the scene: the stage's
// layers (`stageOf`), "as large as fits", the install queue's corner and what is under the pointer (`sceneHit`).

import { SKIN5 } from "@ngfxe/core";

import type { SkinSide } from "../../core/types";
import type { Edges } from "../../shared/layout/occluders";
import { L, MAX_SCALE, type Room } from "./layout";
import type { CaseSide } from "./silhouette";

/** The sides in the scene's order: the anchor is the first shown that places the main display; a key placed in
 *  several views is exposed in the first. */
export const SIDES: readonly SkinSide[] = SKIN5.sides;

/** A box in the scene, CSS pixels. */
export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A shape in the scene, CSS pixels: a rectangle with corner radii `r` (top left, top right, bottom right, bottom
 *  left), an inscribed ellipse, or an even-odd polygon. */
export type Shape =
  { rect: Box; r?: [number, number, number, number] } | { ellipse: Box } | { polygon: [number, number][] };

/** The device an item shows: the phone, or an attached accessory by its id. */
export const PHONE = "phone";

/** The button of the page's own that stands beside the case for a key of the phone's edge or for its lid
 *  (`./edgePills.ts`): its box (a volume rocker's two keys have one button, and its box), the side it is on, the place's
 *  own box on the picture, and which of the button's parts it is. */
export interface Pill {
  readonly box: Box;
  readonly side: CaseSide;
  readonly own: Box;
  readonly part: number;
  readonly of: number;
  readonly on: PillGround;
}

/** What a button's sign stands on: the page, clear of the case; or the case itself where the stage has no room beside
 *  it, a picture's where that is `light` or `dark`, or a `drawn` one's; or, where there is no place for it on that either,
 *  the case's `edge`. */
export type PillGround = "page" | "light" | "dark" | "drawn" | "edge";

/** What the pointer can take in an item: a key (its index in the face) or a move (the pose it leads to), with the
 *  button that stands beside the case for it. */
export type Place = { key: number; shape: Shape; pill?: Pill } | { move: number; shape: Shape; pill?: Pill };

/** A pixel-exact display's laying, device pixels (`ScreenPlace.exact`). */
interface Exact {
  w: number;
  h: number;
  x?: number;
  y?: number;
}

/** A picture's laying in an item, device pixels: its size and the part its body shows (picture pixels). */
export interface Picture {
  photoW: number;
  photoH: number;
  src: [number, number, number, number];
}

/** Where an item draws a display of its device. */
export interface ScreenPlace {
  /** The display's index in the device's `Face.displays`. */
  display: number;
  box: Box;
  /** The whole of it, where `box` is only the part of it that is seen (`./displayZoom.ts`). */
  whole?: Box;
  /** Its centre as laid out (the presenter's own arithmetic: what the stage's light is centred on). */
  centre: [number, number];
  /** Where it is pixel-exact (only the anchor's main display, where the screen's canvas is drawn): its size in
   *  device pixels, a whole number per phone pixel, and its place from the body's corner. Null elsewhere: filtered. */
  exact: Exact | null;
  /** How far the display's picture is turned, clockwise: 0, 90, 180 or 270. */
  rotate: number;
}

/** One item of the scene: one device in one view. */
export interface SceneItem {
  /** Its device (`PHONE`). */
  device: string;
  /** Its view's id (the presenter's `views`). */
  view: string;
  side: SkinSide;
  /** Its box: what the stage's layers and the fit count (a photo's card, the drawn phone's box). */
  box: Box;
  /** Its body in the box, where the device is drawn. */
  body: Box;
  /** Where it stands: the floor's height in the scene. */
  floor: number;
  /** The displays it places. */
  screens: ScreenPlace[];
  /** The keys and the moves it places, in their order (the first that holds a point is under it). */
  places: Place[];
  /** A picture's laying (null: a drawing). */
  picture: Picture | null;
  /** The phone itself, where the picture was read for it (`./edgePills.ts`'s `Close`). */
  reach?: Box;
  /** What a drawing has on its case that no sign may lie on: its earpiece. */
  marks?: Box[];
}

/** The scene: its items in a row, the box holding them and the anchor item everything is laid out from. */
export interface Scene {
  /** The pose shown (an index into `Face.poses`; 0 for a phone of one pose). */
  pose: number;
  /** Device pixels a phone pixel, and device pixels a CSS pixel. */
  scale: number;
  dpr: number;
  /** The corners its drawn items were laid out with (`LayoutAt`'s), which their drawing takes: 1 where none. */
  corner?: number;
  w: number;
  h: number;
  items: SceneItem[];
  anchor: number;
  /** A button beside the case has not the room for its sign: too large for a fit. */
  cramped?: boolean;
  /** What of it has to stand in the stage, where its case runs over the stage's edges (none: all of it, `standing`). */
  kept?: Box;
}

/** What is under the pointer: a device's key, or a move to a pose. */
export type Hit = { device: string; key: number } | { device: string; move: number };

/** Whether a point lies inside a shape (`ngfxe_skin::geom`'s rules): a rectangle by its half-open extent and rounded
 *  corners, an ellipse strictly within, a polygon by even-odd. */
export function contains(s: Shape, x: number, y: number): boolean {
  if ("rect" in s) {
    const { x: rx, y: ry, w, h } = s.rect;
    if (!(x >= rx && y >= ry && x < rx + w && y < ry + h)) return false;
    if (!s.r) return true;
    const [tl, tr, br, bl] = s.r;
    const corner = (cx: number, cy: number, r: number, inX: boolean, inY: boolean) =>
      !(inX && inY) || (x - cx) ** 2 + (y - cy) ** 2 < r * r;
    return (
      corner(rx + tl, ry + tl, tl, x < rx + tl, y < ry + tl) &&
      corner(rx + w - tr, ry + tr, tr, x > rx + w - tr, y < ry + tr) &&
      corner(rx + w - br, ry + h - br, br, x > rx + w - br, y > ry + h - br) &&
      corner(rx + bl, ry + h - bl, bl, x < rx + bl, y > ry + h - bl)
    );
  }
  if ("ellipse" in s) {
    const { x: rx, y: ry, w, h } = s.ellipse;
    const a = w / 2;
    const b = h / 2;
    if (a <= 0 || b <= 0) return false;
    const u = (x - rx - a) / a;
    const v = (y - ry - b) / b;
    return u * u + v * v < 1;
  }
  const p = s.polygon;
  let inside = false;
  for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
    const [ax, ay] = p[i] ?? [0, 0];
    const [bx, by] = p[j] ?? [0, 0];
    if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) inside = !inside;
  }
  return inside;
}

/** Whether a point lies in a box (half-open). */
function inBox(b: Box, x: number, y: number): boolean {
  return x >= b.x && y >= b.y && x < b.x + b.w && y < b.y + b.h;
}

/** What is under a point of the scene: the first placement, in the items' order and each item's, that holds it. The
 *  button beside the case for a key is outside the item's box, the key's own place on the picture is the key too. */
export function sceneHit(scene: Pick<Scene, "items">, x: number, y: number): Hit | null {
  for (const item of scene.items) {
    const within = inBox(item.box, x, y);
    for (const p of item.places) {
      const pill = "key" in p ? p.pill : undefined;
      if (!(contains(p.shape, x, y) && (within || pill)) && !(pill && inBox(pill.own, x, y))) continue;
      return "key" in p ? { device: item.device, key: p.key } : { device: item.device, move: p.move };
    }
  }
  return null;
}

/** The item a device's key is exposed to assistive technology in: the first that places it; -1 where none does. */
export function exposedIn(scene: Pick<Scene, "items">, key: number, device: string = PHONE): number {
  let best = -1;
  let rank = Infinity;
  scene.items.forEach((item, i) => {
    if (item.device !== device || !item.places.some((p) => "key" in p && p.key === key)) return;
    const r = SIDES.indexOf(item.side);
    if (r < rank) {
      rank = r;
      best = i;
    }
  });
  return best;
}

/** A point of an item's picture, in the scene (null for a drawing). */
export function pictureToScene(item: SceneItem, px: number, py: number): [number, number] | null {
  if (!item.picture) return null;
  const [x0, y0, x1, y1] = item.picture.src;
  const { x, y, w, h } = item.body;
  return [x + ((px - x0) * w) / (x1 - x0), y + ((py - y0) * h) / (y1 - y0)];
}

/** Where the sides stand round the anchor: the left view at its left; the right, back, top, bottom and angle at its
 *  right, in that order. */
const RIGHT_OF: readonly SkinSide[] = ["right", "back", "top", "bottom", "angle", "front"];

/** A shape moved by `(dx, dy)`. */
function moved(s: Shape, dx: number, dy: number): Shape {
  if ("rect" in s) {
    const rect = { ...s.rect, x: s.rect.x + dx, y: s.rect.y + dy };
    return s.r ? { rect, r: s.r } : { rect };
  }
  if ("ellipse" in s) return { ellipse: { ...s.ellipse, x: s.ellipse.x + dx, y: s.ellipse.y + dy } };
  return { polygon: s.polygon.map(([x, y]) => [x + dx, y + dy]) };
}

/** An item moved by `(dx, dy)`. */
export function shifted(item: SceneItem, dx: number, dy: number): SceneItem {
  if (dx === 0 && dy === 0) return item;
  const b = (x: Box): Box => ({ ...x, x: x.x + dx, y: x.y + dy });
  return {
    ...item,
    box: b(item.box),
    body: b(item.body),
    ...(item.reach && { reach: b(item.reach) }),
    ...(item.marks && { marks: item.marks.map(b) }),
    floor: item.floor + dy,
    screens: item.screens.map((s) => ({
      ...s,
      box: b(s.box),
      ...(s.whole === undefined ? {} : { whole: b(s.whole) }),
      centre: [s.centre[0] + dx, s.centre[1] + dy],
    })),
    places: item.places.map((p) => ({
      ...p,
      shape: moved(p.shape, dx, dy),
      ...(p.pill ? { pill: { ...p.pill, box: b(p.pill.box), own: b(p.pill.own) } } : {}),
    })),
  };
}

/** The items stood in a row on one floor, the anchor among them: the items, the box and the anchor's index. */
export function row(
  items: readonly SceneItem[],
  anchor: number,
): { items: SceneItem[]; w: number; h: number; anchor: number } {
  const a = items[anchor];
  if (!a || items.length === 1) {
    const w = Math.max(0, ...items.map((i) => i.box.x + i.box.w));
    const h = Math.max(0, ...items.map((i) => i.box.y + i.box.h));
    return { items: [...items], w, h, anchor: Math.max(0, anchor) };
  }
  const left = items.filter((i, k) => k !== anchor && i.side === "left");
  const right = items
    .filter((i, k) => k !== anchor && i.side !== "left")
    .sort((p, q) => RIGHT_OF.indexOf(p.side) - RIGHT_OF.indexOf(q.side));
  const order = [...left.reverse(), a, ...right];
  const floor = Math.max(...order.map((i) => i.floor - i.box.y));
  let x = 0;
  const placed = order.map((i) => {
    const s = shifted(i, x - i.box.x, floor - (i.floor - i.box.y) - i.box.y);
    x += i.box.w;
    return s;
  });
  const h = Math.max(...placed.map((i) => i.box.y + i.box.h));
  return { items: placed, w: x, h, anchor: order.indexOf(a) };
}

/** An item's phone itself: as its picture was read, else its body, less a photo's ground (`L.ground`). */
export function caseBox(i: Pick<SceneItem, "body" | "picture" | "reach">): Box {
  if (i.reach) return i.reach;
  if (i.picture === null) return i.body;
  const g = i.body.h * L.ground;
  return { x: i.body.x + g, y: i.body.y + g, w: i.body.w - 2 * g, h: i.body.h - 2 * g };
}

/** A place on the phone itself: its outline's box, not the button's that stands for it beside the case. */
const ownBox = (p: Place): Box => p.pill?.own ?? shapeBox(p.shape);

/** What of a scene must stand in the stage: its phones, every key and move, and every display (a photo's card and
 *  shadow may be cut; a button beside the case has what room there is, `./edgePills.ts`, and where the picture was read
 *  the place it stands for, drawn a little past the case, is no part of the phone). */
export function standing(scene: Pick<Scene, "items">): Box {
  const boxes = scene.items.flatMap((i) => [
    caseBox(i),
    ...i.places.filter((p) => !(i.reach && p.pill)).map(ownBox),
    ...i.screens.map((d) => d.box),
  ]);
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  return {
    x,
    y,
    w: Math.max(...boxes.map((b) => b.x + b.w)) - x,
    h: Math.max(...boxes.map((b) => b.y + b.h)) - y,
  };
}

/** A room as "as large as fits" reads it: `keep`, what the scene keeps from each edge a bar or the menu stands beside
 *  (none: the edges themselves). */
export type FitRoom = Room & { keep?: Edges | undefined };

/** Whether the scene, centred in the stage, stands in it each way: what must stand (`standing`) within the room's
 *  edges, less its `keep` — across (`x`) and down (`y`). For a fit (a room with its `keep`) one whose buttons are
 *  cramped does not. */
export function standsIn(
  scene: Pick<Scene, "w" | "h" | "items" | "cramped" | "kept">,
  room: Pick<FitRoom, "width" | "height" | "keep">,
): { x: boolean; y: boolean } {
  const e = scene.kept ?? standing(scene);
  if (room.keep && scene.cramped) return { x: false, y: false };
  const k = room.keep ?? { top: 0, right: 0, bottom: 0, left: 0 };
  const dx = (room.width - scene.w) / 2;
  const dy = (room.height - scene.h) / 2;
  return {
    x: e.x + dx >= k.left - 1e-6 && e.x + e.w + dx <= room.width - k.right + 1e-6,
    y: e.y + dy >= k.top - 1e-6 && e.y + e.h + dy <= room.height - k.bottom + 1e-6,
  };
}

/** How far the scene's box with the stage's margin stands out of the room where it stands in all the same
 *  (`standsIn`): what the stage cuts, half each side, without scrolling. */
export function overhang(scene: Pick<Scene, "w" | "h" | "items" | "kept">, room: Pick<Room, "width" | "height">) {
  const stands = standsIn(scene, room);
  return {
    x: stands.x ? Math.max(0, scene.w + 2 * L.margin - room.width) : 0,
    y: stands.y ? Math.max(0, scene.h + 2 * L.margin - room.height) : 0,
  };
}

/** "As large as fits": the largest scale, 1..MAX_SCALE, whose scene stands in the stage (`standsIn`) and keeps every
 *  key and display clear of what floats in the stage's corners in each shape it may take (`floatingSets`); 1 when
 *  none does (the stage then scrolls). */
export function fitScale(
  room: FitRoom,
  at: (scale: number) => Pick<Scene, "w" | "h" | "items" | "cramped" | "kept">,
  clear: readonly (readonly Box[])[] = [],
): number {
  let best = 1;
  for (let s = 1; s <= MAX_SCALE; s++) if (standsClear(at(s), room, clear)) best = s;
  return best;
}

/** The device pixels a photo may have where its display is larger than the glass: 12 million, 48 MB in each of the
 *  copies a browser makes of it (its picture, its shadow's, its layer's), of which a phone's browser holds a page to
 *  about 1.5 GB in all. The photo of a small display has 10 million at the largest scale. */
export const PHOTO_MOST = 12_000_000;

/** The largest scale offered: the last one, from the fit on, whose photos keep to `PHOTO_MOST`, or whose displays stand
 *  whole on the glass (`glass`, device pixels; either way round), where a larger one still shows more. */
export function mostScale(
  glass: readonly [number, number],
  at: (scale: number) => Pick<Scene, "items">,
  fit: number,
): number {
  const [long, short] = [Math.max(...glass), Math.min(...glass)];
  const holds = (s: number) => {
    const { items } = at(s);
    if (items.every(({ picture: p }) => p === null || p.photoW * p.photoH <= PHOTO_MOST)) return true;
    const shown = items.flatMap((i) => i.screens.flatMap(({ exact }) => exact ?? []));
    return shown.length > 0 && shown.every((d) => Math.max(d.w, d.h) <= long && Math.min(d.w, d.h) <= short);
  };
  let most = fit;
  while (most < MAX_SCALE && holds(most + 1)) most++;
  return most;
}

/** Whether a scene stands in the stage with every key and display clear of what floats there, in one of its shapes. */
function standsClear(
  scene: Pick<Scene, "w" | "h" | "items" | "cramped" | "kept">,
  room: FitRoom,
  clear: readonly (readonly Box[])[],
): boolean {
  const stands = standsIn(scene, room);
  return stands.x && stands.y && (clear.length === 0 || clear.some((c) => allClear(scene, room, c)));
}

/** A pose laid out at a scale and a pixel ratio, as far as a fit reads it. */
export type PoseAt = (scale: number, dpr: number) => Pick<Scene, "w" | "h" | "items" | "cramped" | "kept">;

/** "As large as fits" on a phone of several poses: one size for every pose. */
export interface PosesFit {
  /** The largest scale at which every pose stands in the stage (each pose's `fitScale`, the least of them). */
  scale: number;
  /** The pixel ratio the poses are laid out at: the room's, or more where a pose stands out even at the least scale
   *  (a tall phone opened in a short window), to a hundredth. */
  dpr: number;
}

/** "As large as fits" on a phone with several poses: one size every pose stands in, so the phone keeps its size as
 *  it opens and closes. The tallest pose decides; where even the least scale leaves a pose out, the poses are laid
 *  out at a larger pixel ratio (the display no longer pixel-exact). */
export function posesFit(room: FitRoom, poses: readonly PoseAt[], clear: readonly (readonly Box[])[] = []): PosesFit {
  if (poses.length === 0) return { scale: 1, dpr: room.dpr };
  const scale = Math.min(...poses.map((at) => fitScale(room, (s) => at(s, room.dpr), clear)));
  const stand = (dpr: number) =>
    poses.every((at) => {
      const s = standsIn(at(scale, dpr), room);
      return s.x && s.y;
    });
  if (scale > 1 || stand(room.dpr)) return { scale, dpr: room.dpr };
  // the least factor that brings every pose in: doubled until one does, then halved between (a hundredth)
  let lo = 1;
  let hi = 2;
  while (!stand(room.dpr * hi) && hi < 64) {
    lo = hi;
    hi *= 2;
  }
  while (hi - lo > 0.01) {
    const mid = (lo + hi) / 2;
    if (stand(room.dpr * mid)) hi = mid;
    else lo = mid;
  }
  return { scale, dpr: room.dpr * hi };
}

/** How much larger than the crisp size a size between two scales has to be. */
const BETWEEN_GAIN = 1.1;

/** "As large as fits" between two crisp scales, for a wide display, whose next whole step is a large one: the phone
 *  (`poses`: every pose that has its size) laid out at the scale above `fit`, its display drawn there, and at a larger
 *  pixel ratio, shown smaller by as little as brings it into the stage clear of what floats there. Null where the crisp
 *  size stays: larger by less than `gain`, a tenth. Where even the least scale is laid out smaller (`posesFit`), the same, however little larger: a pixel drawn
 *  as four and shown smaller keeps the strokes of small letters, which a pixel shown smaller by itself loses. */
export function betweenFit(
  room: FitRoom,
  poses: readonly PoseAt[],
  fit: PosesFit,
  clear: readonly (readonly Box[])[] = [],
  gain = BETWEEN_GAIN,
): PosesFit | null {
  const scale = fit.scale + 1;
  if (scale > MAX_SCALE) return null;
  const stand = (k: number) =>
    poses.every((at) => {
      const scene = at(scale, room.dpr * k);
      // half a pixel inside the stage: a part of one over its edge would make it scroll
      const inside = standsIn(scene, { ...room, width: room.width - 0.5, height: room.height - 0.5 });
      return inside.x && inside.y && standsClear(scene, room, clear);
    });
  let lo = 1;
  // the least size it is taken at: below the least scale the size `fit` comes to, a hundredth less for the roundings
  const least = fit.dpr > room.dpr ? (1.01 * fit.dpr) / room.dpr : 1 / gain;
  let hi = (scale / fit.scale) * least;
  if (hi <= lo || !stand(hi)) return null;
  // a phone that takes all of its window for less than that, to its last pixel
  const fine = gain < BETWEEN_GAIN ? 0.001 : 0.005;
  while (hi - lo > fine) {
    const mid = (lo + hi) / 2;
    if (stand(mid)) hi = mid;
    else lo = mid;
  }
  return { scale, dpr: room.dpr * hi };
}

/** Whether a scene centred in the stage leaves every key and screen clear of all of `boxes` (`keysClear`). */
export function allClear(
  scene: Pick<Scene, "w" | "h" | "items">,
  room: Pick<Room, "width" | "height">,
  boxes: readonly Box[],
): boolean {
  return boxes.every((b) => keysClear(scene, room, b));
}

/** A shape's bounds: a rectangle's, an ellipse's box, a polygon's extent. */
export function shapeBox(s: Shape): Box {
  if ("rect" in s) return s.rect;
  if ("ellipse" in s) return s.ellipse;
  const xs = s.polygon.map(([x]) => x);
  const ys = s.polygon.map(([, y]) => y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
}

/** Whether a scene centred in the stage leaves every key it places and every display clear of `box` (stage pixels
 *  from its top left corner). */
export function keysClear(scene: Pick<Scene, "w" | "h" | "items">, room: Pick<Room, "width" | "height">, box: Box) {
  const dx = (room.width - scene.w) / 2;
  const dy = (room.height - scene.h) / 2;
  const clear = (k: Box) => {
    const x = k.x + dx;
    const y = k.y + dy;
    return x >= box.x + box.w || x + k.w <= box.x || y >= box.y + box.h || y + k.h <= box.y;
  };
  return scene.items.every(
    (i) =>
      i.places.every((p) => (!("key" in p) || clear(ownBox(p))) && (p.pill === undefined || clear(p.pill.box))) &&
      i.screens.every((d) => clear(d.box)),
  );
}

/** The largest display of a scene centred in the stage (stage pixels from its top left corner); null without one. */
export function largestScreen(
  scene: Pick<Scene, "w" | "h" | "items">,
  room: Pick<Room, "width" | "height">,
): Box | null {
  const boxes = scene.items.flatMap((i) => i.screens.map((d) => d.box));
  const at = boxes.reduce<Box | null>((most, b) => (most !== null && most.w * most.h >= b.w * b.h ? most : b), null);
  return at && { ...at, x: at.x + (room.width - scene.w) / 2, y: at.y + (room.height - scene.h) / 2 };
}

/** A size, CSS pixels: what floats on the stage as its shell measured it (the chrome's own, never the model's). */
export interface Size {
  w: number;
  h: number;
}

/** The box of what floats in the stage's corner (`size` as measured), where the bars' arrow is: the bottom right one, or
 *  where that corner of the glass is on a page on its side (`rail`: the side the bar stands at). */
export function cornerBox(room: Pick<Room, "width" | "height">, size: Size, rail: "left" | "right" | null = null): Box {
  const w = Math.min(size.w, room.width);
  return {
    x: rail === "left" ? 0 : room.width - w,
    y: rail === "right" ? 0 : room.height - size.h,
    w,
    h: size.h,
  };
}

/** What floats on the stage: the hidden bars' tab as measured (null: not drawn yet), and the toasts' lane on an upright
 *  phone's window, as the kit places it (`toastLane`), one line's height just above the bar, two lines' along the
 *  stage's top, the theme's and never measured. The controls are in the bars. */
export interface Floating {
  tab: Size | null;
  lane?: { one: number; two: number } | null;
}

/** Where a stage stands and what floats on it. */
export interface FloatingAt {
  /** A phone's window whose page stands. */
  upright: boolean;
  /** The bars' tab lies over the stage: they are hidden, or stand over it themselves, where nothing changes its size as
   *  they come and go. */
  tab: boolean;
  /** The side the phone's bar stands at on a page on its side. */
  rail?: "left" | "right" | null;
  sizes: Floating;
}

/** The shapes what floats on the stage may take, each the set of boxes "as large as fits" keeps keys and screens
 *  clear of (`fitScale`'s `clear`): the hidden bars' tab in its corner; upright with the bar shown, the toasts' lane
 *  just above it or along the stage's top (8 px from its edges, 4 above the bar, as the kit's `toastLane` stands). */
export function floatingSets(room: Pick<Room, "width" | "height">, at: FloatingAt): Box[][] {
  const { tab, lane } = at.sizes;
  if (at.tab) return [tab ? [cornerBox(room, tab, at.rail)] : []];
  if (!at.upright || !lane) return [[]];
  return [
    [{ x: 8, y: room.height - 4 - lane.one, w: room.width - 16, h: lane.one }],
    [{ x: 8, y: 8, w: room.width - 16, h: lane.two }],
  ];
}
