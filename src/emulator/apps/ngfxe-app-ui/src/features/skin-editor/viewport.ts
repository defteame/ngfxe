// SPDX-License-Identifier: MPL-2.0
// The canvas's view: zoom (screen pixels per picture pixel) and the picture point at the canvas's middle, from half the
// whole picture's fit to 64:1; the fit shows the frame whole with a margin (at most 16:1). Each change returns a new
// value. Fits use the room the bars leave (`Inset`).

/** A point or a size, `[x, y]`. */
export type Pair = readonly [number, number];

/** How the canvas shows its view: fitted (refitted as the canvas resizes), the zoom, and the picture point at its
 *  middle. */
export interface CanvasView {
  fit: boolean;
  zoom: number;
  centre: Pair;
}

/** The most the canvas zooms: a picture pixel sixty-four screen pixels. */
export const MAX_ZOOM = 64;

/** The most a fit zooms (a small frame, a box brought into view): a picture pixel sixteen screen pixels. */
export const FIT_MOST = 16;

/** The most the selection brought into view zooms (Shift+2). */
export const SELECTION_MOST = 8;

/** From this zoom a photo's pixels are drawn as squares. */
export const PIXELATED_FROM = 4;

/** From this zoom a photo's pixels are ruled (its pixel grid). */
export const PIXEL_GRID_FROM = 8;

/** The margin round the frame at the fit, screen pixels: at most an eighth of the room each way, so a short room (a
 *  phone's window on its side) is filled by the frame rather than by its margin. */
const MARGIN = 24;

/** The zoom of one step of the zoom's buttons and keys. */
export const ZOOM_STEP = Math.SQRT2;

/** What the canvas's bars cover at each of its edges, screen pixels: what a fit leaves out of its room. */
export interface Inset {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

export const NO_INSET: Inset = { left: 0, top: 0, right: 0, bottom: 0 };

/** The room of a canvas of `size` less `inset`: never under a quarter of the canvas each way, so a narrow canvas
 *  fits under its bars rather than into a sliver. */
export function roomOf(size: Pair, inset: Inset): readonly [number, number, number, number] {
  const fit = (lo: number, hi: number, whole: number): [number, number] => {
    const over = Math.max(0, lo + hi - (whole * 3) / 4);
    const k = lo + hi > 0 ? 1 - over / (lo + hi) : 1;
    return [lo * k, whole - (lo + hi) * k];
  };
  const [x, w] = fit(inset.left, inset.right, size[0]);
  const [y, h] = fit(inset.top, inset.bottom, size[1]);
  return [x, y, w, h];
}

/** The fit: the frame `[x, y, w, h]` whole in the room of a canvas of `size` (less `inset`), its middle at the room's
 *  (never above `most`, 16:1 unless said). */
export function fitView(
  frame: readonly [number, number, number, number],
  size: Pair,
  most = FIT_MOST,
  inset: Inset = NO_INSET,
): CanvasView {
  const [x, y, w, h] = frame;
  const [rx, ry, rw, rh] = roomOf(size, inset);
  const margin = (side: number) => Math.min(MARGIN, side / 8);
  const room: Pair = [Math.max(rw - 2 * margin(rw), 1), Math.max(rh - 2 * margin(rh), 1)];
  const zoom = w > 0 && h > 0 ? Math.min(room[0] / w, room[1] / h, most) : 1;
  // the frame's middle at the room's: the canvas's middle that much the other way
  const off: Pair = [rx + rw / 2 - size[0] / 2, ry + rh / 2 - size[1] / 2];
  return { fit: true, zoom, centre: [x + w / 2 - off[0] / zoom, y + h / 2 - off[1] / zoom] };
}

/** The room without the bars at the canvas's foot (`inset`), and what each of their parts covers (`floats`, `[x, y, w,
 *  h]` in canvas pixels: the zoom's cluster in its corner). */
export interface Loose {
  readonly inset: Inset;
  readonly floats: readonly (readonly [number, number, number, number])[];
}

/** How far a fitted frame keeps from a float it stands beside, screen pixels. */
const FLOAT_GAP = 4;

/** The fit (`fitView`) in the room the bars leave (`inset`), or a larger one without the foot's band (`loose`) where the
 *  frame fitted there stands clear of every part of the foot: the whole room (a cluster in a corner beside a narrow
 *  frame costs it no height, and it stands in the canvas's middle), else the room beside the parts where they stand on
 *  one side; the largest of those. */
export function fitClear(
  frame: readonly [number, number, number, number],
  size: Pair,
  inset: Inset,
  loose: Loose | null,
  most = FIT_MOST,
): CanvasView {
  const tight = fitView(frame, size, most, inset);
  if (loose === null || loose.floats.length === 0) return tight;
  const [x, y, w, h] = frame;
  const g = FLOAT_GAP;
  const clear = (v: CanvasView) => {
    const [ax, ay] = toScreen(v, [x, y], size);
    const [bx, by] = toScreen(v, [x + w, y + h], size);
    return loose.floats.every(
      ([fx, fy, fw, fh]) => bx + g <= fx || ax - g >= fx + fw || by + g <= fy || ay - g >= fy + fh,
    );
  };
  const lefts = loose.floats.map((f) => f[0]);
  const rights = loose.floats.map((f) => f[0] + f[2]);
  const rooms: Inset[] = [loose.inset];
  // the parts all in the right half: the room left of them; all in the left half: the room right of them
  if (Math.min(...lefts) >= size[0] / 2)
    rooms.push({ ...loose.inset, right: Math.max(loose.inset.right, size[0] - Math.min(...lefts) + g) });
  if (Math.max(...rights) <= size[0] / 2)
    rooms.push({ ...loose.inset, left: Math.max(loose.inset.left, Math.max(...rights) + g) });
  return rooms
    .map((room) => fitView(frame, size, most, room))
    .filter(clear)
    .reduce((best, v) => (v.zoom > best.zoom ? v : best), tight);
}

/** The least zoom: half the fit of the whole picture (`picture`: its width and height), whatever its frame. */
export function leastZoom(picture: Pair, size: Pair): number {
  return fitView([0, 0, picture[0], picture[1]], size).zoom / 2;
}

/** `v` zoomed to `zoom` (between `leastZoom` and 64:1) about the screen point `at`, which stays put; at the fit's
 *  zoom, the fit. */
export function zoomAbout(
  v: CanvasView,
  zoom: number,
  at: Pair,
  size: Pair,
  frame: readonly [number, number, number, number],
  picture: Pair,
  inset: Inset = NO_INSET,
): CanvasView {
  const fit = fitView(frame, size, FIT_MOST, inset);
  const z = Math.min(Math.max(zoom, Math.min(leastZoom(picture, size), fit.zoom)), MAX_ZOOM);
  if (Math.abs(z - fit.zoom) <= fit.zoom * 1e-9) return fit;
  const p = toPicture(v, at, size);
  return { fit: false, zoom: z, centre: [p[0] - (at[0] - size[0] / 2) / z, p[1] - (at[1] - size[1] / 2) / z] };
}

/** `v` at 1:1, a picture pixel a screen pixel, its middle where it is. */
export function oneToOne(v: CanvasView): CanvasView {
  return { fit: false, zoom: 1, centre: v.centre };
}

/** The box `[x, y, w, h]` (picture pixels) whole in the room of a canvas of `size` (less `inset`), its middle at the
 *  room's, the fit's margin round it (never past `most`, 16:1 unless said). */
export function zoomToBox(
  box: readonly [number, number, number, number],
  size: Pair,
  most = FIT_MOST,
  inset: Inset = NO_INSET,
): CanvasView {
  return { ...fitView(box, size, most, inset), fit: false };
}

/** `v` moved by `d` screen pixels (the picture follows the pointer: a drag right shows more of the left). */
export function panBy(v: CanvasView, d: Pair): CanvasView {
  return { fit: false, zoom: v.zoom, centre: [v.centre[0] - d[0] / v.zoom, v.centre[1] - d[1] / v.zoom] };
}

/** A picture's point on the screen (in the canvas's own pixels, from its top left corner). */
export function toScreen(v: CanvasView, p: Pair, size: Pair): Pair {
  return [(p[0] - v.centre[0]) * v.zoom + size[0] / 2, (p[1] - v.centre[1]) * v.zoom + size[1] / 2];
}

/** The picture's point at a point of the canvas. */
export function toPicture(v: CanvasView, s: Pair, size: Pair): Pair {
  return [v.centre[0] + (s[0] - size[0] / 2) / v.zoom, v.centre[1] + (s[1] - size[1] / 2) / v.zoom];
}

/** The transform that draws the picture's pixels on the canvas (an SVG group's). */
export function transformOf(v: CanvasView, size: Pair): string {
  const [x, y] = toScreen(v, [0, 0], size);
  return `translate(${x.toFixed(3)} ${y.toFixed(3)}) scale(${v.zoom.toFixed(6)})`;
}

/** A zoom in words, as a ratio: `4:1` from 1:1 up, `1:2.5` below. */
export function zoomWords(zoom: number): string {
  const round = (n: number) => (Math.round(n * 10) / 10).toString();
  return zoom >= 1 ? `${round(zoom)}:1` : `1:${round(1 / zoom)}`;
}
