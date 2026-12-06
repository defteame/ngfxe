// SPDX-License-Identifier: MPL-2.0
// The emulator's mark: what the maker reads of `public/favicon.svg` and refuses, its drawing, its PNG and ICO written
// and read back, the committed icons held to it, and the top bar's mark drawn from the same file.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { deflateSync, inflateSync } from "node:zlib";

import { render } from "@testing-library/react";
import { createElement } from "react";
import { describe, expect, it } from "vitest";

import {
  APP_SIZES,
  ICO_SIZES,
  icoOf,
  iconsOf,
  imagesOfIco,
  MASKABLE,
  outlines,
  PNG_SIZE,
  pixelsOf,
  pngOf,
  readMark,
  rgbaOfPng,
  TOUCH,
} from "./mark";
import { Brand } from "../../features/chrome/Brand";

const app = join(import.meta.dirname, "..", "..", "..");
const svg = readFileSync(join(app, "public", "favicon.svg"), "utf8");
const mark = readMark(svg);
const deflate = (raw: Uint8Array) => deflateSync(raw);
const inflate = (z: Uint8Array) => inflateSync(z);
const square = (d: string, top: [number, number, number] = [10, 20, 30]) =>
  readMark(
    `<svg viewBox="0 0 4 4"><path fill="#${top.map((c) => c.toString(16).padStart(2, "0")).join("")}" fill-rule="evenodd" d="${d}"/></svg>`,
  );
const alpha = (rgba: Uint8Array, size: number, x: number, y: number) => rgba[(y * size + x) * 4 + 3];
/** The icons' test's own budget, ms (module head of that test). */
const ICONS_MS = 180_000;

describe("the mark", () => {
  it("is the page's icon: one path in a 64-unit box, two outlines, a grey gradient top to bottom", () => {
    expect(mark.box).toBe(64);
    expect(mark.top).toEqual([0x9b, 0x9b, 0x9b]);
    expect(mark.bottom).toEqual([0x6b, 0x6b, 0x6b]);
    const [body, screen, ...rest] = outlines(mark.d);
    expect(rest).toEqual([]);
    const box = (pts: [number, number][]) => [
      Math.min(...pts.map((p) => p[0])),
      Math.min(...pts.map((p) => p[1])),
      Math.max(...pts.map((p) => p[0])),
      Math.max(...pts.map((p) => p[1])),
    ];
    // the body: 1..63 high, at its widest 26.3 wide about the middle; the screen 16 wide, high in the body
    const [x0, y0, x1, y1] = box(body ?? []);
    expect([y0, y1]).toEqual([1, 63]);
    expect(x0).toBeCloseTo(18.85, 2);
    expect(x1).toBeCloseTo(45.15, 2);
    expect(box(screen ?? [])).toEqual([24, 12.4, 40, 29.2]);
  });

  it("refuses a file it cannot draw as the file does", () => {
    expect(() => readMark(svg.replace('viewBox="0 0 64 64"', 'viewBox="0 0 64 32"'))).toThrow(/square/);
    expect(() => readMark(svg.replace('fill-rule="evenodd" ', ""))).toThrow(/even-odd/);
    expect(() =>
      readMark(svg.replace("</svg>", '<path fill="#000" fill-rule="evenodd" d="M0 0H1V1Z"/></svg>')),
    ).toThrow(/2 paths/);
    expect(() => readMark(svg.replace('y2="1"', 'y2="0" x2="1"'))).toThrow(/top to bottom/);
    expect(() => outlines("m0 0h1v1z")).toThrow(/absolute/);
    expect(() => outlines("M0 0Q1 1 2 2Z")).toThrow(/Q is not/);
  });

  it("covers each pixel by its share, even-odd, coloured by its fill", () => {
    // a square on whole pixels: full inside, nothing outside
    const whole = pixelsOf(square("M1 1H3V3H1Z"), 4);
    expect([0, 1, 2, 3].map((x) => alpha(whole, 4, x, 1))).toEqual([0, 255, 255, 0]);
    expect([...whole.subarray((1 * 4 + 1) * 4, (1 * 4 + 1) * 4 + 4)]).toEqual([10, 20, 30, 255]);
    // half a pixel across and a quarter down: the shares exact along the row and to a sixteenth down it
    const half = pixelsOf(square("M0.5 0H1.5V0.25H0.5Z"), 4);
    expect([alpha(half, 4, 0, 0), alpha(half, 4, 1, 0)]).toEqual([32, 32]);
    // a square within a square: the inner one a hole
    const ring = pixelsOf(square("M0 0H4V4H0ZM1 1H3V3H1Z"), 4);
    expect([0, 1, 2, 3].map((x) => alpha(ring, 4, x, 1))).toEqual([255, 0, 0, 255]);
    // on a ground, opaque, the edge mixed
    const laid = pixelsOf(square("M0.5 0H4V4H0.5Z", [0, 0, 0]), 4, 1, [255, 255, 255]);
    expect([...laid.subarray(0, 4)]).toEqual([128, 128, 128, 255]);
  });

  it("draws the 6220's outline: transparent at the corners, the screen cut out, the gradient down the body", () => {
    const size = 64;
    const px = pixelsOf(mark, size);
    expect(alpha(px, size, 0, 0)).toBe(0);
    expect(alpha(px, size, 32, 20)).toBe(0); // the screen
    expect(alpha(px, size, 32, 8)).toBe(255); // above the screen
    expect(alpha(px, size, 32, 45)).toBe(255); // below it
    expect(alpha(px, size, 20, 30)).toBe(255); // the left edge's inside at its widest
    expect(alpha(px, size, 18, 30)).toBe(0); // outside it
    const tone = (y: number) => px[(y * size + 32) * 4];
    expect(tone(2)).toBeGreaterThan(tone(60) ?? 0);
  });

  it("has no colour: every grey in the file, the icons' and each colour scheme's, red, green and blue alike", () => {
    const colours = [...svg.matchAll(/#([0-9a-f]{6})/gi)].map((m) => m[1] ?? "");
    expect(colours.length).toBe(6);
    for (const c of colours) expect([c.slice(2, 4), c.slice(4, 6)]).toEqual([c.slice(0, 2), c.slice(0, 2)]);
    // a browser's tab: dark grey on a light one, light grey on a dark one
    expect(svg).toMatch(/prefers-color-scheme: light\) \{ path \{ fill: url\(#on-light\) \} \}/);
    expect(svg).toMatch(/prefers-color-scheme: dark\) \{ path \{ fill: url\(#on-dark\) \} \}/);
  });

  it("writes PNGs and an ICO that read back as drawn", () => {
    const px = pixelsOf(mark, 32);
    const png = pngOf(32, px, deflate);
    const back = rgbaOfPng(png, inflate);
    expect([back.width, back.height]).toEqual([32, 32]);
    expect([...back.rgba]).toEqual([...px]);
    const ico = icoOf([16, 256].map((size) => ({ size, png: pngOf(size, pixelsOf(mark, size), deflate) })));
    expect(imagesOfIco(ico).map((e) => [e.size, rgbaOfPng(e.png, inflate).width])).toEqual([
      [16, 16],
      [256, 256],
    ]);
  });

  // the icons drawn again in full — every size of both programs' icons and the touch icon — take some 15 s of an idle
  // host's time, and more than the suite's 30 s beside a gate: this test's own budget is the work's
  it("is what the committed icons hold (`npm run icons` writes them)", { timeout: ICONS_MS }, () => {
    const made = iconsOf(svg, deflate);
    const read = (path: string) => new Uint8Array(readFileSync(path));
    const pictures = (bytes: Uint8Array) =>
      bytes[0] === 0x89
        ? [rgbaOfPng(bytes, inflate)]
        : imagesOfIco(bytes).map((e) => ({ size: e.size, ...rgbaOfPng(e.png, inflate) }));
    // the desktop app's program and the firmware studio's: the same mark — the emulator's desktop app beside this app,
    // the firmware studio in its own product
    for (const icons of [
      join(app, "..", "ngfxe-desktop", "icons"),
      join(app, "..", "..", "..", "firmware-tools", "apps", "ngfxe-fw-studio", "icons"),
    ]) {
      const ico = pictures(read(join(icons, "icon.ico")));
      expect(ico.map((p) => ("size" in p ? p.size : 0))).toEqual([...ICO_SIZES]);
      expect(ico).toEqual(pictures(made.ico));
      const png = pictures(read(join(icons, "icon.png")));
      expect(png[0]?.width).toBe(PNG_SIZE);
      expect(png).toEqual(pictures(made.png));
    }
    const touch = pictures(read(join(app, "public", "apple-touch-icon.png")));
    expect(touch[0]?.width).toBe(TOUCH.size);
    expect(touch[0]?.rgba.every((v, i) => i % 4 !== 3 || v === 255)).toBe(true);
    expect(touch).toEqual(pictures(made.touch));
    // the installable page's: the mark alone at 192 and 512, and the maskable one on white
    for (const { size, png } of made.app) {
      const kept = pictures(read(join(app, "public", `icon-${size}.png`)));
      expect(kept[0]?.width).toBe(size);
      expect(kept).toEqual(pictures(png));
    }
    expect(made.app.map((a) => a.size)).toEqual([...APP_SIZES]);
    const maskable = pictures(read(join(app, "public", "icon-maskable-512.png")));
    expect(maskable[0]?.width).toBe(MASKABLE.size);
    expect(maskable).toEqual(pictures(made.maskable));
  });

  it("keeps the maskable icon's mark inside the circle every launcher's mask keeps", () => {
    const size = MASKABLE.size;
    const rgba = pixelsOf(mark, size, MASKABLE.scale, MASKABLE.ground);
    // the safe zone: a circle of 40 % of the icon's width about its middle; outside it only the ground
    let inked = 0;
    let farthest = 0;
    let clear = true;
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const at = (y * size + x) * 4;
        clear &&= rgba[at + 3] === 255;
        if (rgba[at] === 255 && rgba[at + 1] === 255 && rgba[at + 2] === 255) continue;
        inked++;
        farthest = Math.max(farthest, Math.hypot(x + 0.5 - size / 2, y + 0.5 - size / 2));
      }
    }
    expect(clear).toBe(true);
    expect(farthest).toBeLessThanOrEqual(0.4 * size);
    // and the mark is the icon's, not a speck: more than a fifth of the safe circle
    expect(inked).toBeGreaterThan(0.2 * Math.PI * (0.4 * size) ** 2);
  });

  it("is the page's icon alone: the top bar shows the wordmark, no mark", () => {
    const { container } = render(createElement(Brand));
    expect(container.querySelector("svg[data-mark]")).toBeNull();
    expect(container.querySelector("svg[data-wordmark]")).not.toBeNull();
  });
});
