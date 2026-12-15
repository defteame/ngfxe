// SPDX-License-Identifier: MPL-2.0
// Where the keys go: the one home of the generic phone's layout rules, from the board's key set (the screen behind its
// glass; soft keys and green and red keys round the navigation key; the 3 × 4 digit block; volume left, push-to-talk
// right, power on top). Connectors and keys with no place ("Other keys") are the menu's. A place whose key the board
// lacks stays empty, so a new board needs no change here. The drawing is `./drawn.ts`'s; the picture face's layout is
// `photoGeometry`.

import { MAX_SCALE, glassOf, pictureSize } from "@ngfxe/core";

import type { Face, KeyKind, SkinRect, SkinView } from "../../core/types";
import type { Room } from "../../shared/layout/room";
import { CONNECTORS, DIGITS, NAV } from "./keys";

/** The largest scale "as large as fits" tries: the options' (`ngfxe_app_model::options::MAX_SCALE`, generated). */
export { MAX_SCALE };

/** How a monochrome display's glass looks; null for a colour one. */
export { glassOf };

/** The stage's measures round the phone, CSS pixels. */
export const L = {
  /** The stage's own margin round the scene (CSS pixels): small — a photo's card already keeps its shadow clear —, so
   *  that "as large as fits" reaches the next size where the room allows it (a phone's window). */
  margin: 4,
  /** The photo's card around it. */
  cardPad: 10,
  /** The ground a photo's frame keeps round the phone, a share of its height (the built-in pictures' 16 pixels):
   *  where the phone stands, and what of the picture the stage may cut. */
  ground: 0.016,
} as const;

/** A key placed in the panel: its index and whether it plugs (else it is pressed). */
export interface PanelKey {
  key: number;
  plug: boolean;
}

/** Which of the board's keys goes where on the drawn phone (key indexes into `Face.names`). */
export interface DrawnKeys {
  power?: number;
  volup?: number;
  voldown?: number;
  /** The push-to-talk key (the 5140's, on its right side). */
  ptt?: number;
  lsk?: number;
  rsk?: number;
  send?: number;
  end?: number;
  nav: Partial<Record<(typeof NAV)[number], number>>;
  /** The navigation key's centre, where it is a key of its own (a five-way key's). */
  select?: number;
  /** The 12 places of the digit block, row by row: a key, or nothing where the board lacks it. */
  digits: (number | undefined)[];
  /** The connectors the board has, in the panel's order. */
  connectors: PanelKey[];
  /** The keys this layout has no place for: a board's new ones. */
  others: PanelKey[];
}

/** Places the board's keys: each key once, in the order of places of record — of a phone that opens,
 *  the keys its pose reaches (`reached`; none given: every key), the others neither placed nor the menu's. The
 *  connectors are apart: the menu lists every plug, whatever the pose. */
export function drawnKeys(
  names: readonly string[],
  kinds: readonly KeyKind[],
  reached: ReadonlySet<number> | null = null,
): DrawnKeys {
  const placed = names.map((_, k) => reached !== null && !reached.has(k));
  const take = (name: string): number | undefined => {
    const k = names.indexOf(name);
    if (k < 0 || placed[k] === true) return undefined;
    placed[k] = true;
    return k;
  };
  const out: DrawnKeys = { nav: {}, digits: [], connectors: [], others: [] };
  const set = (slot: "power" | "volup" | "voldown" | "ptt" | "select" | "lsk" | "rsk" | "send" | "end") => {
    const k = take(slot);
    if (k !== undefined) out[slot] = k;
  };
  set("power");
  set("volup");
  set("voldown");
  set("ptt");
  for (const arm of NAV) {
    const k = take(arm);
    if (k !== undefined) out.nav[arm] = k;
  }
  set("select");
  set("lsk");
  set("rsk");
  set("send");
  set("end");
  out.digits = DIGITS.map((d) => take(d));
  for (const c of CONNECTORS) {
    const k = names.indexOf(c);
    if (k < 0) continue;
    placed[k] = true;
    out.connectors.push({ key: k, plug: kinds[k] === "plug" });
  }
  names.forEach((_, k) => {
    if (placed[k] !== true) {
      placed[k] = true;
      out.others.push({ key: k, plug: kinds[k] === "plug" });
    }
  });
  return out;
}

/** The photo face's geometry in device pixels (`photoGeometry`'s): the photo's size and the screen in it. */
export interface PhotoGeometry {
  /** The photo, resampled to exactly this size. */
  photoW: number;
  photoH: number;
  /** The screen's offset in the photo, and its size. */
  lcdX: number;
  lcdY: number;
  lcdW: number;
  lcdH: number;
  /** The part of the photo the photo rectangle shows, in its pixels: `x0, y0, x1, y1`. */
  src: [number, number, number, number];
}

/** What a photo's layout reads of a view: its frame, and where it draws the main display — how far the display's
 *  picture is turned there, clockwise (0 where not given). */
export interface PhotoPlace {
  view: Pick<SkinView, "frame">;
  screen: Readonly<SkinRect>;
  rotate?: number;
}

/** Whether a display turned by `rotate` degrees lies on its side: its box's width its height, and its height its
 *  width. */
export function onItsSide(rotate: number | undefined): boolean {
  return rotate === 90 || rotate === 270;
}

/** What the picture's layout reads of a face: its main display's size, and its glass where it has a monochrome one. */
export type LaidDisplay = Pick<Face, "lcd_w" | "lcd_h"> & Partial<Pick<Face, "displays">>;

/** Lays out the photo so its display's area lands on exactly the screen's device pixels. A monochrome glass's cells are
 *  drawn at times a pixel off their shape (whole pixels high where they nearly are): the photo then keeps the size
 *  their width gives it, never stretched, with the screen in the middle of its place. */
export function photoGeometry(face: LaidDisplay, photo: PhotoPlace, scale: number): PhotoGeometry {
  const n = Math.max(1, Math.trunc(scale));
  const side = onItsSide(photo.rotate);
  const glass = glassOf(face);
  const [pw, ph] = pictureSize(face.lcd_w, face.lcd_h, n, glass);
  const [lw, lh] = side ? [ph, pw] : [pw, ph];
  const [px, py, dw, dh] = photo.screen;
  const [fx, fy, fw, fh] = photo.view.frame;
  const across = lw / Math.max(dw, 1);
  const down = lh / Math.max(dh, 1);
  const cells = side ? down : across;
  const [sx, sy] = glass === null ? [across, down] : [cells, cells];
  // the screen's corner in the photo: its place's, or its place's less half of what the screen is larger by
  const [dx, dy] = glass === null ? [px, py] : [px + (dw - lw / sx) / 2, py + (dh - lh / sy) / 2];
  const photoW = Math.round(fw * sx);
  const photoH = Math.round(fh * sy);
  const lcdX = Math.round((dx - fx) * sx);
  const lcdY = Math.round((dy - fy) * sy);
  const x0 = dx - lcdX / sx;
  const y0 = dy - lcdY / sy;
  return { photoW, photoH, lcdX, lcdY, lcdW: lw, lcdH: lh, src: [x0, y0, x0 + photoW / sx, y0 + photoH / sy] };
}

/** Lengths on the sides of a box: left, top, right and bottom. */
export type Sides = readonly [number, number, number, number];

/** The lengths on the sides of a box turned clockwise by `rotate` degrees, each gone along with its side. */
export function turnedSides([left, top, right, bottom]: Sides, rotate: number | undefined): Sides {
  if (rotate === 90) return [bottom, left, top, right];
  if (rotate === 180) return [right, bottom, left, top];
  if (rotate === 270) return [top, right, bottom, left];
  return [left, top, right, bottom];
}

/** How far a monochrome display's glass goes on round its cells in the phone's own window (`FaceGlass.round`), device
 *  pixels at `scale`; none for a colour display. What shows of it where no picture has that window. */
export function glassRound(face: LaidDisplay, scale: number): Sides {
  const glass = glassOf(face);
  if (glass === null) return [0, 0, 0, 0];
  const px = (um: number) => Math.round((um * scale) / Math.max(glass.pitch[0], 1));
  const [left, top, right, bottom] = glass.round;
  return [px(left), px(top), px(right), px(bottom)];
}

/** How far a monochrome display's glass is drawn round its cells at `scale`, device pixels on every side: a tenth of
 *  the cells' width, which reaches under the casing all round a picture's window, and as far as the phone's own goes
 *  (`glassRound`); none for a colour display. */
export function glassMargin(face: LaidDisplay, scale: number): number {
  return glassOf(face) === null ? 0 : Math.max(Math.round((face.lcd_w * scale) / 10), ...glassRound(face, scale));
}

/** How many device pixels a photo's pixel is at scale 1: its display's, the mean of both ways; a monochrome glass's
 *  cells' across, which alone size its photo (`photoGeometry`). */
export function photoScale(face: LaidDisplay, { screen, rotate }: Pick<PhotoPlace, "screen" | "rotate">): number {
  const [across, down] = onItsSide(rotate) ? [face.lcd_h, face.lcd_w] : [face.lcd_w, face.lcd_h];
  const [w, h] = [across / Math.max(screen[2], 1), down / Math.max(screen[3], 1)];
  if (glassOf(face) !== null) return onItsSide(rotate) ? h : w;
  return (w + h) / 2;
}

/** The stage's room (`../../shared/layout/room.ts`'s: the window's, less the shell's bars and the menu). */
export type { Room };

/** A scale kept to 1..MAX_SCALE. */
export function clampScale(s: number): number {
  return Math.min(MAX_SCALE, Math.max(1, Math.trunc(s)));
}
