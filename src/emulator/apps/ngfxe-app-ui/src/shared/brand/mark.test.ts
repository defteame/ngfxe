// SPDX-License-Identifier: MPL-2.0
// The emulator's mark: what the maker reads of `public/favicon.svg` and refuses, its drawing on the icons' grounds, its
// PNG and ICO written and read back, every app's committed icons held to it, and the top bar without it.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { deflateSync, inflateSync } from "node:zlib";

import { render } from "@testing-library/react";
import { createElement } from "react";
import { describe, expect, it } from "vitest";

import {
  APP_SIZES,
  GROUND,
  ICO_SIZES,
  icoOf,
  iconsOf,
  imagesOfIco,
  INK,
  MASKABLE_SIZE,
  ON_SQUARE,
  ON_TILE,
  outlines,
  PNG_SIZE,
  pixelsOf,
  pngOf,
  readMark,
  rgbaOfPng,
  SQUARE,
  TILE,
  TOUCH_SIZE,
} from "./mark";
import { Brand } from "../../features/chrome/Brand";

const app = join(import.meta.dirname, "..", "..", "..");
// the desktop app beside this one, and the other two products' apps
const desktop = join(app, "..", "ngfxe-desktop");
const studio = join(app, "..", "..", "..", "firmware-tools", "apps", "ngfxe-fw-studio");
const studioPage = join(app, "..", "..", "..", "firmware-tools", "apps", "ngfxe-fw-studio-ui");
const catalogPage = join(app, "..", "..", "..", "product-catalog", "apps", "ngfxe-catalog-browser");

const svg = readFileSync(join(app, "public", "favicon.svg"), "utf8");
const mark = readMark(svg);
const deflate = (raw: Uint8Array) => deflateSync(raw);
const inflate = (z: Uint8Array) => inflateSync(z);
/** Every icon as the maker draws it: some seconds of a busy computer's time, so once, outside any test's own. */
const made = iconsOf(svg, deflate);

const pixel = (rgba: Uint8Array, size: number, x: number, y: number) => [
  ...rgba.subarray((y * size + x) * 4, (y * size + x) * 4 + 4),
];
const ink = [...INK, 255];
const ground = [...GROUND, 255];
const clear = [0, 0, 0, 0];

interface Picture {
  width: number;
  height: number;
  rgba: Uint8Array;
}

/** A file's pictures: a PNG's one, an ICO's in its order. */
const pictures = (bytes: Uint8Array): Picture[] =>
  (bytes[0] === 0x89 ? [bytes] : imagesOfIco(bytes).map((e) => e.png)).map((png) => rgbaOfPng(png, inflate));

/** What is wrong with a file's pictures beside the maker's, in words; nothing where they are the same. */
function wrong(have: Picture[], want: Picture[]): string[] {
  const sizes = (p: Picture[]) => p.map((i) => `${i.width}x${i.height}`).join(", ");
  if (sizes(have) !== sizes(want)) return [`the file holds ${sizes(have)}, the maker draws ${sizes(want)}`];
  return want.flatMap((w, n) => {
    const h = have[n]?.rgba ?? new Uint8Array(0);
    const off: number[] = [];
    for (let i = 0; i < w.width * w.height; i++)
      if ([0, 1, 2, 3].some((c) => h[i * 4 + c] !== w.rgba[i * 4 + c])) off.push(i);
    const first = off[0];
    if (first === undefined) return [];
    const [x, y] = [first % w.width, Math.floor(first / w.width)];
    const [is, should] = [pixel(h, w.width, x, y).join(" "), pixel(w.rgba, w.width, x, y).join(" ")];
    return [
      `at ${sizes([w])}, ${off.length} pixels are not the maker's: the first, ${x},${y}, is ${is}, not ${should}`,
    ];
  });
}

describe("the mark", () => {
  it("is the page's icon: one path in a 64-unit box, two outlines, the same left and right", () => {
    expect(mark.box).toBe(64);
    const [body, screen, ...rest] = outlines(mark.d);
    expect(rest).toEqual([]);
    const box = (pts: [number, number][]) => [
      Math.min(...pts.map((p) => p[0])),
      Math.min(...pts.map((p) => p[1])),
      Math.max(...pts.map((p) => p[0])),
      Math.max(...pts.map((p) => p[1])),
    ];
    // the body: 1..63 high, at its widest 26.4 wide about the middle; the screen 17 square, high in the body
    const [x0 = 0, y0, x1 = 0, y1] = box(body ?? []);
    expect([y0, y1]).toEqual([1, 63]);
    expect(x0 + x1).toBeCloseTo(64, 2);
    expect(x1 - x0).toBeCloseTo(26.42, 2);
    expect(box(screen ?? [])).toEqual([23.506, 12.098, 40.494, 29.086]);
  });

  it("refuses a file it cannot draw as the file does", () => {
    expect(() => readMark(svg.replace('viewBox="0 0 64 64"', 'viewBox="0 0 64 32"'))).toThrow(/square/);
    expect(() => readMark(svg.replace('fill-rule="evenodd" ', ""))).toThrow(/even-odd/);
    expect(() =>
      readMark(svg.replace("</svg>", '<path fill="#000" fill-rule="evenodd" d="M0 0H1V1Z"/></svg>')),
    ).toThrow(/2 paths/);
    expect(() => readMark(svg.replace("<path ", '<path transform="scale(2)" '))).toThrow(/transform/);
    expect(() => outlines("m0 0h1v1z")).toThrow(/absolute/);
    expect(() => outlines("M0 0Q1 1 2 2Z")).toThrow(/Q is not/);
    expect(() => outlines("M0 0A1 1 0 0 1 2 2Z")).toThrow(/A is not/);
  });

  it("covers each pixel by its share, even-odd, the mark's colour mixed into the ground's", () => {
    const four = (d: string) => ({ box: 4, d });
    const whole = four("M0 0H4V4H0Z");
    // a square on whole pixels: the mark's colour inside, the ground's outside
    const one = pixelsOf(whole, four("M1 1H3V3H1Z"), 4);
    expect([0, 1, 2, 3].map((x) => pixel(one, 4, x, 1))).toEqual([ground, ink, ink, ground]);
    // half a pixel across and a quarter down: an eighth of the way from 0x10 to 0xed
    const share = pixelsOf(whole, four("M0.5 0H1.5V0.25H0.5Z"), 4);
    expect([pixel(share, 4, 0, 0), pixel(share, 4, 1, 0)]).toEqual([
      [44, 44, 44, 255],
      [44, 44, 44, 255],
    ]);
    // a square within a square: the inner one a hole
    const ring = pixelsOf(whole, four("M0 0H4V4H0ZM1 1H3V3H1Z"), 4);
    expect([0, 1, 2, 3].map((x) => pixel(ring, 4, x, 1))).toEqual([ink, ground, ground, ink]);
    // a ground that covers half a pixel: half transparent, nothing beyond it
    const half = pixelsOf(four("M0 0H2.5V4H0Z"), four("M0 0H1V4H0Z"), 4);
    expect([0, 1, 2, 3].map((x) => pixel(half, 4, x, 1))).toEqual([ink, ground, [...GROUND, 128], clear]);
  });

  it("stands near white on a near black tile with rounded corners, or on the whole square", () => {
    const size = 512;
    const tile = pixelsOf(TILE, mark, size, ON_TILE);
    expect(pixel(tile, size, 0, 0)).toEqual(clear);
    expect(pixel(tile, size, 511, 511)).toEqual(clear);
    expect(pixel(tile, size, 112, 0)).toEqual(ground); // the corner's end
    // 400 high, the ground above it, below it, beside it and through its screen
    expect([55, 56, 455, 456].map((y) => pixel(tile, size, 256, y)[0])).toEqual([0x10, 0xed, 0xed, 0x10]);
    expect(pixel(tile, size, 256, 168)).toEqual(ground);
    expect(pixel(tile, size, 256, 300)).toEqual(ink);
    expect(pixel(tile, size, 160, 300)).toEqual(ground);
    const square = pixelsOf(SQUARE, mark, size, ON_SQUARE);
    expect(square.every((v, i) => i % 4 !== 3 || v === 255)).toBe(true);
    expect([90, 91, 420, 421].map((y) => pixel(square, size, 256, y)[0])).toEqual([0x10, 0xed, 0xed, 0x10]);
  });

  it("is sharp in the smallest icons: the screen a rectangle of the ground's colour with no grey about it", () => {
    /** The screen's box, where every pixel in it is the ground's and every one about it the mark's. */
    const screen = (rgba: Uint8Array, size: number): number[] | null => {
      const mid = size / 2;
      const is = (x: number, y: number, c: number[]) => pixel(rgba, size, x, y).every((v, i) => v === c[i]);
      let top = 0;
      while (top < size && !is(mid, top, ink)) top++;
      while (top < size && is(mid, top, ink)) top++;
      let [left, bottom] = [mid, top];
      while (left > 0 && is(left - 1, top, ground)) left--;
      while (bottom < size && is(mid, bottom, ground)) bottom++;
      const right = size - left;
      for (let x = left; x < right; x++) if (!is(x, top - 1, ink) || !is(x, bottom, ink)) return null;
      for (let y = top; y < bottom; y++) {
        for (let x = left; x < right; x++) if (!is(x, y, ground)) return null;
      }
      return [left, top, right, bottom];
    };
    const icons = new Map(imagesOfIco(made.ico).map((e) => [e.size, rgbaOfPng(e.png, inflate).rgba]));
    const at = (size: number) => screen(icons.get(size) ?? new Uint8Array(0), size);
    expect(at(16)).toEqual([6, 4, 10, 8]);
    expect(at(24)).toEqual([9, 6, 15, 12]);
    expect(at(32)).toEqual([13, 8, 19, 15]);
    // the page's outline scaled down to them has no such edges
    for (const size of [16, 24, 32]) expect(screen(pixelsOf(TILE, mark, size, ON_TILE), size)).toBeNull();
  });

  it("has no colour in a browser's tab: near black on a light one, near white on a dark one, a mid grey else", () => {
    const greys = [...svg.matchAll(/fill(?:: |=")#([0-9a-f]{6})\b/gi)].map((m) => m[1] ?? "");
    expect(greys).toEqual(["111111", "ededed", "808080"]);
    expect(svg).not.toMatch(/gradient|stop-color|url\(/i);
    expect(svg).toContain("@media (prefers-color-scheme: light) { path { fill: #111111 } }");
    expect(svg).toContain("@media (prefers-color-scheme: dark) { path { fill: #ededed } }");
    // the path's own, where neither rule is read: 3.9:1 or more on a white tab and on a dark one (WCAG's contrast)
    const light = (grey: number) => ((grey / 255 + 0.055) / 1.055) ** 2.4 + 0.05;
    expect(light(0xff) / light(0x80)).toBeGreaterThan(3.9);
    expect(light(0x80) / light(0x22)).toBeGreaterThan(3.9);
  });

  it("writes PNGs and an ICO that read back as drawn", () => {
    const px = pixelsOf(TILE, mark, 48, ON_TILE);
    const png = pngOf(48, px, deflate);
    const back = rgbaOfPng(png, inflate);
    expect([back.width, back.height]).toEqual([48, 48]);
    expect([...back.rgba]).toEqual([...px]);
    const ico = icoOf([16, 256].map((size) => ({ size, png: pngOf(size, pixelsOf(TILE, mark, size), deflate) })));
    expect(imagesOfIco(ico).map((e) => [e.size, rgbaOfPng(e.png, inflate).width])).toEqual([
      [16, 16],
      [256, 256],
    ]);
  });

  it("is what every app's committed icons hold (`npm run icons` writes them)", () => {
    const held = (path: string, want: Uint8Array) =>
      wrong(pictures(new Uint8Array(readFileSync(path))), pictures(want));
    // the desktop app's program and the firmware studio's
    for (const program of [desktop, studio]) {
      expect(held(join(program, "icons", "icon.ico"), made.ico)).toEqual([]);
      expect(held(join(program, "icons", "icon.png"), made.png)).toEqual([]);
    }
    // the page's home-screen icon and the installable page's
    expect(held(join(app, "public", "apple-touch-icon.png"), made.touch)).toEqual([]);
    for (const { size, png } of made.app) expect(held(join(app, "public", `icon-${size}.png`), png)).toEqual([]);
    expect(held(join(app, "public", "icon-maskable-512.png"), made.maskable)).toEqual([]);
    // each at the sizes its readers ask for
    const widths = (bytes: Uint8Array) => pictures(bytes).map((p) => p.width);
    expect(widths(made.ico)).toEqual([...ICO_SIZES]);
    expect([made.png, made.touch, made.maskable].map(widths)).toEqual([[PNG_SIZE], [TOUCH_SIZE], [MASKABLE_SIZE]]);
    expect(made.app.map((a) => [a.size, ...widths(a.png)])).toEqual(APP_SIZES.map((size) => [size, size]));
  });

  it("tells a wrong file by its sizes, or by the first pixel that is not the maker's", () => {
    const picture = (size: number, scale: number): Picture => ({
      width: size,
      height: size,
      rgba: pixelsOf(TILE, mark, size, scale),
    });
    const want = [picture(48, ON_TILE), picture(64, ON_TILE)];
    expect(wrong(want, want)).toEqual([]);
    expect(wrong([picture(48, ON_TILE)], want)).toEqual(["the file holds 48x48, the maker draws 48x48, 64x64"]);
    const spot = { ...picture(64, ON_TILE), rgba: pixelsOf(TILE, mark, 64, ON_TILE) };
    spot.rgba.set([255, 0, 0, 255], (40 * 64 + 32) * 4);
    expect(wrong([picture(48, ON_TILE), spot], want)).toEqual([
      "at 64x64, 1 pixels are not the maker's: the first, 32,40, is 255 0 0 255, not 237 237 237 255",
    ]);
  });

  it("is the firmware studio's and the catalog browser's page icon, the same file", () => {
    for (const page of [studioPage, catalogPage])
      expect(readFileSync(join(page, "public", "favicon.svg"), "utf8")).toBe(svg);
  });

  it("stays inside the circle every launcher's mask keeps, on the whole square", () => {
    for (const size of [MASKABLE_SIZE, TOUCH_SIZE]) {
      const rgba = pixelsOf(SQUARE, mark, size, ON_SQUARE);
      // the safe zone: a circle of 40 % of the icon's width about its middle; outside it only the ground
      let inked = 0;
      let farthest = 0;
      for (let y = 0; y < size; y++) {
        for (let x = 0; x < size; x++) {
          if (rgba[(y * size + x) * 4] === GROUND[0]) continue;
          inked++;
          farthest = Math.max(farthest, Math.hypot(x + 0.5 - size / 2, y + 0.5 - size / 2));
        }
      }
      expect(farthest).toBeLessThanOrEqual(0.4 * size);
      // and the mark is the icon's, not a speck: more than a fifth of the safe circle
      expect(inked).toBeGreaterThan(0.2 * Math.PI * (0.4 * size) ** 2);
    }
  });

  it("is the page's icon alone: the top bar shows the wordmark, no mark", () => {
    const { container } = render(createElement(Brand));
    expect(container.querySelector("svg[data-mark]")).toBeNull();
    expect(container.querySelector("svg[data-wordmark]")).not.toBeNull();
  });
});
