// SPDX-License-Identifier: MPL-2.0
// Placeholder pictures for the test catalog: a phone's outline on white in each view the catalog records, its body
// tinted by the record's colour, as a lossless WebP (`./webp.ts`). No photograph: the catalog's press photos never
// enter a test or a committed picture.
import { webp } from "./webp.ts";

type Rgb = [number, number, number];

const WHITE: Rgb = [255, 255, 255];
const LINE: Rgb = [110, 115, 128];
const SCREEN: Rgb = [236, 240, 245];

/** Body tints by the colour names the catalog's records use; [[tintOf]] gives grey for any other. */
const TINTS: Record<string, Rgb> = {
  "dark grey": [205, 208, 214],
  grey: [214, 216, 220],
  silver: [226, 228, 232],
  black: [170, 172, 178],
  pink: [240, 200, 214],
  rose: [240, 200, 214],
  red: [236, 178, 178],
  blue: [186, 204, 238],
  purple: [212, 196, 236],
  bronze: [226, 204, 178],
  teal: [176, 222, 216],
  olive: [212, 220, 176],
  "light green": [200, 232, 196],
  white: [246, 246, 246],
};

export function tintOf(colour: string | null | undefined): Rgb {
  return TINTS[(colour ?? "").toLowerCase()] ?? [218, 220, 226];
}

/** An RGBA canvas on white that draws shapes from their signed distance, with anti-aliased edges. */
class Canvas {
  readonly data: Uint8Array;
  readonly width: number;
  readonly height: number;
  constructor(width: number, height: number) {
    this.width = width;
    this.height = height;
    this.data = new Uint8Array(width * height * 4).fill(255);
  }

  private blend(x: number, y: number, [r, g, b]: Rgb, alpha: number): void {
    if (alpha <= 0 || x < 0 || y < 0 || x >= this.width || y >= this.height) return;
    const i = (y * this.width + x) * 4;
    const a = Math.min(1, alpha);
    this.data[i] = Math.round((this.data[i] ?? 255) * (1 - a) + r * a);
    this.data[i + 1] = Math.round((this.data[i + 1] ?? 255) * (1 - a) + g * a);
    this.data[i + 2] = Math.round((this.data[i + 2] ?? 255) * (1 - a) + b * a);
  }

  /** Fills and strokes a shape: `sdf` is its signed distance at a point (negative inside), `box` its bounds. */
  shape(
    sdf: (x: number, y: number) => number,
    box: [x0: number, y0: number, x1: number, y1: number],
    fill: Rgb | null,
    stroke: Rgb | null,
    weight: number,
  ): void {
    const pad = weight + 2;
    const x0 = Math.max(0, Math.floor(box[0] - pad));
    const y0 = Math.max(0, Math.floor(box[1] - pad));
    const x1 = Math.min(this.width, Math.ceil(box[2] + pad));
    const y1 = Math.min(this.height, Math.ceil(box[3] + pad));
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const d = sdf(x + 0.5, y + 0.5);
        if (fill !== null) this.blend(x, y, fill, 0.5 - d);
        if (stroke !== null) this.blend(x, y, stroke, weight / 2 + 0.5 - Math.abs(d));
      }
    }
  }

  webp(): Uint8Array {
    return webp(this.data, this.width, this.height);
  }
}

/** The signed distance to a rounded rectangle (corner radius `r`), sheared along x by `shear` about its centre. */
function roundRect(cx: number, cy: number, hx: number, hy: number, r: number, shear = 0) {
  return (x: number, y: number) => {
    const px = x - shear * (y - cy);
    const qx = Math.abs(px - cx) - hx + r;
    const qy = Math.abs(y - cy) - hy + r;
    return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
  };
}

function circle(cx: number, cy: number, r: number, shear = 0, about = cy) {
  return (x: number, y: number) => Math.hypot(x - shear * (y - about) - cx, y - cy) - r;
}

/** Draws a phone's front in a box: body, screen, navigation key and a twelve-key keypad. */
function front(c: Canvas, x0: number, y0: number, w: number, h: number, tint: Rgb, shear = 0): void {
  const cx = x0 + w / 2;
  const cy = y0 + h / 2;
  const line = Math.max(2, w / 70);
  const wide = (w * 0.64) / 2;
  const tall = (h * 0.88) / 2;
  c.shape(
    roundRect(cx, cy, wide, tall, wide * 0.42, shear),
    [cx - wide - h * Math.abs(shear), cy - tall, cx + wide + h * Math.abs(shear), cy + tall],
    tint,
    LINE,
    line,
  );
  const sy = cy - tall * 0.52;
  c.shape(
    roundRect(cx + shear * (sy - cy), sy, wide * 0.62, tall * 0.26, w * 0.03, shear),
    [cx - wide, sy - tall * 0.3, cx + wide, sy + tall * 0.3],
    SCREEN,
    LINE,
    line,
  );
  const ny = cy - tall * 0.06;
  c.shape(
    roundRect(cx + shear * (ny - cy), ny, wide * 0.24, tall * 0.045, tall * 0.045, shear),
    [cx - wide, ny - tall * 0.1, cx + wide, ny + tall * 0.1],
    WHITE,
    LINE,
    line,
  );
  for (let row = 0; row < 4; row++) {
    for (let col = 0; col < 3; col++) {
      const kx = cx + (col - 1) * wide * 0.48;
      const ky = cy + tall * (0.16 + row * 0.19);
      const r = wide * 0.13;
      c.shape(
        circle(kx + shear * (ky - cy), ky, r),
        [kx - r - 4 + shear * (ky - cy), ky - r - 4, kx + r + 4 + shear * (ky - cy), ky + r + 4],
        WHITE,
        LINE,
        line * 0.8,
      );
    }
  }
}

function back(c: Canvas, x0: number, y0: number, w: number, h: number, tint: Rgb): void {
  const cx = x0 + w / 2;
  const cy = y0 + h / 2;
  const line = Math.max(2, w / 70);
  const wide = (w * 0.64) / 2;
  const tall = (h * 0.88) / 2;
  c.shape(roundRect(cx, cy, wide, tall, wide * 0.42), [cx - wide, cy - tall, cx + wide, cy + tall], tint, LINE, line);
  const ky = cy - tall * 0.66;
  c.shape(circle(cx, ky, wide * 0.2), [cx - wide, ky - wide * 0.3, cx + wide, ky + wide * 0.3], SCREEN, LINE, line);
  c.shape(
    roundRect(cx, cy + tall * 0.22, wide * 0.7, tall * 0.5, wide * 0.18),
    [cx - wide, cy - tall * 0.3, cx + wide, cy + tall * 0.75],
    null,
    LINE,
    line * 0.8,
  );
  for (let i = -1; i <= 1; i++) {
    const gx = cx + i * wide * 0.16;
    const gy = cy - tall * 0.38;
    c.shape(circle(gx, gy, wide * 0.035), [gx - 6, gy - 6, gx + 6, gy + 6], LINE, null, 0);
  }
}

function side(c: Canvas, w: number, h: number, tint: Rgb, flip: boolean): void {
  const cx = w / 2;
  const cy = h / 2;
  const line = Math.max(2, w / 40);
  const wide = (w * 0.3) / 2;
  const tall = (h * 0.88) / 2;
  c.shape(roundRect(cx, cy, wide, tall, wide * 0.8), [cx - wide, cy - tall, cx + wide, cy + tall], tint, LINE, line);
  const kx = flip ? cx + wide : cx - wide;
  c.shape(
    roundRect(kx, cy - tall * 0.45, wide * 0.18, tall * 0.1, wide * 0.1),
    [kx - wide, cy - tall * 0.6, kx + wide, cy - tall * 0.3],
    tint,
    LINE,
    line * 0.8,
  );
}

function edge(c: Canvas, w: number, h: number, tint: Rgb): void {
  const cx = w / 2;
  const cy = h / 2;
  const line = Math.max(2, h / 60);
  const wide = (w * 0.8) / 2;
  const tall = (h * 0.16) / 2;
  c.shape(roundRect(cx, cy, wide, tall, tall * 0.9), [cx - wide, cy - tall, cx + wide, cy + tall], tint, LINE, line);
  c.shape(
    roundRect(cx, cy, wide * 0.12, tall * 0.35, tall * 0.3),
    [cx - wide, cy - tall, cx + wide, cy + tall],
    WHITE,
    LINE,
    line * 0.8,
  );
}

function box(c: Canvas, w: number, h: number, tint: Rgb): void {
  const line = Math.max(2, w / 120);
  c.shape(
    roundRect(w / 2, h / 2, w * 0.4, h * 0.38, 6),
    [w * 0.1, h * 0.12, w * 0.9, h * 0.88],
    [244, 245, 247],
    LINE,
    line,
  );
  c.shape(roundRect(w / 2, h * 0.25, w * 0.4, 0.5, 0), [w * 0.1, h * 0.24, w * 0.9, h * 0.26], null, LINE, line);
  front(c, w * 0.62, h * 0.32, w * 0.2, h * 0.5, tint);
}

/** A placeholder picture of a view in a colour, `width` × `height` pixels, as a WebP. An unknown view draws the
 *  front; `group` draws the given colours side by side. */
export function drawPicture(
  view: string,
  colour: string | null,
  width: number,
  height: number,
  group: readonly string[] = [],
): Uint8Array {
  const c = new Canvas(width, height);
  const tint = tintOf(colour);
  if (view === "back") back(c, 0, 0, width, height, tint);
  else if (view === "left" || view === "right") side(c, width, height, tint, view === "right");
  else if (view === "top" || view === "bottom") edge(c, width, height, tint);
  else if (view === "angled") front(c, width * 0.08, 0, width * 0.84, height, tint, -0.12);
  else if (view === "box") box(c, width, height, tint);
  else if (view === "group") {
    const colours = group.length > 0 ? group : [colour ?? "grey"];
    const each = width / colours.length;
    colours.forEach((col, i) => front(c, i * each, height * 0.1, each, height * 0.8, tintOf(col)));
  } else if (view === "detail") {
    const r = Math.min(width, height) * 0.3;
    c.shape(circle(width / 2, height / 2, r), [0, 0, width, height], tint, LINE, Math.max(2, r / 20));
  } else front(c, 0, 0, width, height, tint);
  return c.webp();
}
