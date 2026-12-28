// SPDX-License-Identifier: MPL-2.0
// The phone's measures on the stage: a monochrome display's glass, the geometry of a picture round its display
// (`photoGeometry`), and the scales. The drawn phone's geometry is `./drawn.ts`'s, where its keys go `./keys.ts`'s.

import { MAX_SCALE, glassOf, pictureSize } from "@ngfxe/core";

import type { Face, SkinRect, SkinView } from "../../core/types";
import type { Room } from "../../shared/layout/room";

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

/** The display a pose shows a person: the main one where it is seen in it, else the pose's first; null for a pose that
 *  shows none. */
export function seenDisplay(face: Pick<Face, "poses" | "displays">, pose: number): number | null {
  const p = face.poses[pose];
  const shown = p ? p.displays : face.displays.length > 0 ? face.displays.map((_, i) => i) : [0];
  return shown.includes(0) ? 0 : (shown[0] ?? null);
}

/** The display whose pixels a scale counts in a pose, which the scene draws exactly: the main one, so a phone keeps one
 *  size as it opens and closes; a communicator's, a phone closed and another machine open, the one it shows. */
export function scaleDisplay(face: Pick<Face, "form" | "poses" | "displays">, pose: number): number {
  return face.form === "communicator" ? (seenDisplay(face, pose) ?? 0) : 0;
}

/** One of a face's displays as the layout reads it (`LaidDisplay`). */
export function laidDisplay(face: Pick<Face, "lcd_w" | "lcd_h" | "displays">, display: number): LaidDisplay {
  const d = face.displays[display];
  return display === 0 || d === undefined ? face : { lcd_w: d.w, lcd_h: d.h, displays: [d] };
}

/** A key placed in the panel: its index and whether it plugs (else it is pressed). */
export interface PanelKey {
  key: number;
  plug: boolean;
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

/** What the picture's layout reads of a display: its size, and its glass where it is a monochrome one; of a face, its main
 *  display's. */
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
