// SPDX-License-Identifier: MPL-2.0
// The Generic phone's geometry (`./drawn.ts`'s other shape) where a person works it with its display wide before them:
// keys in a column beside the display, and under it, on the phone's other half, a keyboard. So a communicator is drawn
// open, and a phone whose front is one wide display. Every measure is a share of the display's width (`u`), a hundred and
// eightieth, near a bar phone's unit at the same scale, so a key's print is as large on both.
//
// It knows places, never keys, as the bar phone's does: the columns are there where a key is beside the display or a
// navigation key is on the front (over the left column), the keyboard where a key is on one. Its keys lie in their rows
// and columns as their phone gives them. A key of any other place is drawn too, under the rest: none is left out.

import { CORNER, discPart, type DrawnLayout, type On, type PlacedKey } from "./drawn";
import { placeOrder, type KeyPlace } from "./keys";
import type { Shape } from "./scene";

/** The display's width, in `u`. */
const DISPLAY = 180;
/** The least unit, CSS pixels: a small scale still makes a phone a person can press. */
const MIN_UNIT = 1.5;
/** The frame round the display's picture, in `u`. */
const FRAME = 2.4;
/** The display's distance from the body's top, and from what is under it. */
const OVER = 12;
const UNDER = 10;
/** A column beside the display: its keys' width, the disc's radius, the distances to the display and the body's edge, and
 *  the body beside the display where no column is. */
const COLUMN = 18;
const DISC = 14;
const INNER = 4;
const OUTER = 6;
const BARE = 22;
/** The tallest key of a column, and the least. */
const TALL = 16;
const LOW = 7;
/** The keyboard: its distance from the body's sides, from the fold and from the body's end, and a row's height. */
const SIDE = 9;
const FOLD = 8;
const END = 9;
const ROW = 9;
/** The gap between two keys. */
const GAP = 1;
/** An edge's key, its length and its distance from the one before it. */
const EDGE = 18;

type Side = On<"display">["side"];

/** Whether keys placed so are a wide phone's (else a bar phone's, `drawnLayout`). */
export function isWide(placed: readonly PlacedKey[]): boolean {
  return placed.some(({ place }) => place.on === "display" || place.on === "keyboard");
}

/** The drawn phone laid out for the keys `placed`, the main display `mainW` CSS pixels wide, the display shown `w × h`
 *  (null: none shown); corners `corner` times `CORNER`. */
export function wideLayout(
  placed: readonly PlacedKey[],
  mainW: number,
  shown: { w: number; h: number } | null,
  corner = 1,
): DrawnLayout {
  const u = Math.max(MIN_UNIT, mainW / DISPLAY);
  const c = Number.isFinite(corner) && corner > 0 ? corner : 0;
  const bump = Math.max(5, 2.2 * u);
  const x0 = bump;
  const y0 = bump;
  const lw = shown?.w ?? mainW;
  const lh = shown?.h ?? mainW / 2;
  const frame = Math.max(4, FRAME * u);
  const on = <K extends KeyPlace["on"]>(part: K) => placed.map((k) => k.place).filter((p): p is On<K> => p.on === part);
  const box = (x: number, y: number, w: number, h: number): Shape => {
    const r = Math.min(CORNER.cap * u * c, w / 2, h / 2);
    return { rect: { x, y, w, h }, r: [r, r, r, r] };
  };

  // the columns: the navigation key over the left one, a disc where one of its arms is a key
  const arms = on("nav");
  const disc = arms.some((p) => p.at !== "centre");
  const lone = arms.length > 0 && !disc;
  const inColumn = (side: Side) =>
    placed
      .map((k) => k.place)
      .filter(
        (p) =>
          ((p.on === "display" || p.on === "beside") && p.side === side) || (side === "left" && lone && p.on === "nav"),
      )
      .sort((a, b) => placeOrder(a) - placeOrder(b));
  const columns = { left: inColumn("left"), right: inColumn("right") };
  const wide = {
    left: disc ? 2 * DISC : columns.left.length > 0 ? COLUMN : 0,
    right: columns.right.length > 0 ? COLUMN : 0,
  };
  const room = (side: Side) => (wide[side] > 0 ? INNER + wide[side] + OUTER : BARE) * u;
  const glassW = lw + 2 * frame;
  const W = room("left") + glassW + room("right");
  const glass = {
    x: x0 + room("left"),
    y: y0 + OVER * u,
    w: glassW,
    h: lh + 2 * frame,
    r: Math.min(Math.max(3 * Math.min(c, 1), CORNER.glass * u * c), lh / 2),
  };
  const middle = {
    left: glass.x - (INNER + wide.left / 2) * u,
    right: glass.x + glass.w + (INNER + wide.right / 2) * u,
  };
  const shapes = new Map<number, Shape>();
  let nav: DrawnLayout["nav"] = disc
    ? {
        cx: middle.left,
        cy: glass.y + DISC * u,
        r: DISC * u,
        centre: 6 * u,
        select: arms.some((p) => p.at === "centre"),
      }
    : null;
  if (nav) for (const p of arms) shapes.set(placeOrder(p), discPart(p.at, nav, 1.4 * u));
  // a column's keys share the display's height, those under the disc what it leaves; a full column goes on under it
  let end = glass.y + glass.h;
  for (const side of ["left", "right"] as const) {
    const keys = columns[side];
    if (keys.length === 0) continue;
    const from = glass.y + (side === "left" && disc ? (2 * DISC + 4) * u : 0);
    const share = (glass.y + glass.h - from + GAP * u) / keys.length - GAP * u;
    const h = Math.min(TALL * u, Math.max(LOW * u, share));
    const all = keys.length * (h + GAP * u) - GAP * u;
    const top = Math.max(from, from + (glass.y + glass.h - from - all) / 2);
    keys.forEach((p, i) => {
      const y = top + i * (h + GAP * u);
      shapes.set(placeOrder(p), box(middle[side] - (COLUMN / 2) * u, y, COLUMN * u, h));
    });
    end = Math.max(end, top + all);
  }
  let y = end + UNDER * u;

  // the keyboard: rows and columns as given, from side to side of the other half
  const cells = on("keyboard");
  const fold = cells.length > 0 ? y : null;
  let keypad: DrawnLayout["keypad"] = null;
  if (cells.length > 0) {
    const across = Math.max(...cells.map((p) => p.start + p.width));
    const rows = Math.max(...cells.map((p) => p.row + p.rows));
    keypad = { x: x0 + SIDE * u, y: y + FOLD * u, w: W - 2 * SIDE * u, h: rows * ROW * u - GAP * u };
    const eighth = (keypad.w + GAP * u) / across;
    for (const p of cells) {
      const x = keypad.x + p.start * eighth;
      const top = keypad.y + p.row * ROW * u;
      const [w, h] = [p.width * eighth - GAP * u, p.rows * ROW * u - GAP * u];
      const parts = cells.filter((o) => o.part !== undefined && o.row === p.row && o.start === p.start);
      if (p.part === undefined) {
        shapes.set(placeOrder(p), box(x, top, w, h));
        continue;
      }
      // a navigation key among them: a disc in its place, or a round key where its middle alone is one
      const r = Math.min(w, h) / 2;
      const at = { cx: x + w / 2, cy: top + h / 2, r, centre: 0.42 * r };
      const ring = parts.some((o) => o.part !== "centre");
      if (ring && nav === null) nav = { ...at, select: parts.some((o) => o.part === "centre") };
      shapes.set(placeOrder(p), discPart(p.part, ring ? at : { ...at, centre: r }, 0.1 * r));
    }
    y = keypad.y + keypad.h + END * u;
  }

  // a key of a keypad's row: under the rest, three a row
  const pads = [...new Set(on("pad").map((p) => p.row))].sort((a, b) => a - b);
  if (pads.length > 0) {
    if (cells.length > 0) y -= (END - GAP) * u;
    const w = 2 * COLUMN * u;
    const left = x0 + (W - 3 * w - 2 * GAP * u) / 2;
    for (const p of on("pad"))
      shapes.set(
        placeOrder(p),
        box(left + p.col * (w + GAP * u), y + pads.indexOf(p.row) * ROW * u, w, (ROW - GAP) * u),
      );
    y += (pads.length * ROW - GAP + END) * u;
  }
  const H = y - y0;

  // an edge's keys: bumps on the body's sides beside the display, on the top from its middle to the right
  const b = Math.min(bump * CORNER.bump * c, bump);
  for (const p of on("edge")) {
    const along = p.slot * (EDGE + 2 * GAP) * u;
    if (p.side === "top") {
      const x = x0 + W / 2 + along;
      shapes.set(placeOrder(p), { rect: { x, y: y0 - bump, w: EDGE * u, h: bump }, r: [b, b, 0, 0] });
      continue;
    }
    const rect = { x: p.side === "left" ? x0 - bump : x0 + W, y: glass.y + along, w: bump, h: EDGE * u };
    shapes.set(placeOrder(p), { rect, r: p.side === "left" ? [b, 0, 0, b] : [0, b, b, 0] });
  }

  const shapeOf = (place: KeyPlace): Shape => {
    const shape = shapes.get(placeOrder(place));
    if (shape === undefined) throw new Error(`a key ${JSON.stringify(place)} is drawn nowhere`);
    return shape;
  };
  const corners = Math.min(CORNER.body * u * c, H / 4);
  return {
    box: { x: 0, y: 0, w: W + 2 * bump, h: H + bump },
    body: { x: x0, y: y0, w: W, h: H },
    u,
    radius: { top: corners, bottom: corners },
    bump,
    glass,
    screen: { x: glass.x + frame, y: glass.y + frame, w: lw, h: lh },
    pane: null,
    earpiece: null,
    mic: null,
    fold,
    nav,
    keypad,
    keys: placed.map(({ key, place }) => ({ key, place, shape: shapeOf(place) })),
  };
}
