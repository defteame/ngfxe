// SPDX-License-Identifier: MPL-2.0
// The mock phone's screen: a test pattern (colour bars, a checkerboard, the last key pressed in a small font) drawn as
// the real core draws the LCD (RGBA, each LCD pixel a `scale × scale` block, dimmed as the backlight fades: 40 % unlit
// to 100 % at full light, each channel `v × f / 100`, integer), so an app built against the mock sizes and scales its
// canvas exactly as it will for the real phone.

import { MAX_SCALE } from "../generated/protocol.ts";

/** The mock's LCD, pixels across and down (the size of the DCT-4 phones' main display). */
export const MOCK_LCD = { width: 128, height: 128 } as const;

/** A picture as a canvas holds it. */
export interface Picture {
  width: number;
  height: number;
  rgba: Uint8ClampedArray<ArrayBuffer>;
}

// 3 × 5 glyphs, a row a digit (bit 2 left), for what the mock writes
const GLYPHS: Record<string, readonly number[]> = {
  "0": [7, 5, 5, 5, 7],
  "1": [2, 6, 2, 2, 7],
  "2": [7, 1, 7, 4, 7],
  "3": [7, 1, 3, 1, 7],
  "4": [5, 5, 7, 1, 1],
  "5": [7, 4, 7, 1, 7],
  "6": [7, 4, 7, 5, 7],
  "7": [7, 1, 1, 2, 2],
  "8": [7, 5, 7, 5, 7],
  "9": [7, 5, 7, 1, 7],
  A: [2, 5, 7, 5, 5],
  B: [6, 5, 6, 5, 6],
  C: [3, 4, 4, 4, 3],
  D: [6, 5, 5, 5, 6],
  E: [7, 4, 6, 4, 7],
  F: [7, 4, 6, 4, 4],
  G: [3, 4, 5, 5, 3],
  H: [5, 5, 7, 5, 5],
  I: [7, 2, 2, 2, 7],
  J: [1, 1, 1, 5, 2],
  K: [5, 5, 6, 5, 5],
  L: [4, 4, 4, 4, 7],
  M: [5, 7, 7, 5, 5],
  N: [6, 5, 5, 5, 5],
  O: [2, 5, 5, 5, 2],
  P: [6, 5, 6, 4, 4],
  Q: [2, 5, 5, 6, 3],
  R: [6, 5, 6, 5, 5],
  S: [3, 4, 2, 1, 6],
  T: [7, 2, 2, 2, 2],
  U: [5, 5, 5, 5, 7],
  V: [5, 5, 5, 5, 2],
  W: [5, 5, 7, 7, 5],
  X: [5, 5, 2, 5, 5],
  Y: [5, 5, 2, 2, 2],
  Z: [7, 1, 2, 4, 7],
  "*": [0, 5, 2, 5, 0],
  "#": [5, 7, 5, 7, 5],
  "-": [0, 0, 7, 0, 0],
  ":": [0, 2, 0, 2, 0],
  " ": [0, 0, 0, 0, 0],
};

/** What the mock's screen shows. */
export interface MockScreen {
  /** The phone is on (off: black). */
  powered: boolean;
  /** The display's backlight, percent. */
  light: number;
  /** A line of text: the last key the phone got. */
  text: string;
  /** Counts the pictures (a bar moves with it). */
  frame: number;
  /** A live camera's newest frame (RGBA), shown instead of the bars and the checkerboard. */
  camera?: { width: number; height: number; rgba: Uint8Array } | null;
}

/** The LCD's pixels (RGB), `MOCK_LCD` large. */
export function mockLcd(s: MockScreen): Uint8Array {
  const { width: w, height: h } = MOCK_LCD;
  const rgb = new Uint8Array(w * h * 3);
  if (!s.powered) {
    return rgb;
  }
  const put = (x: number, y: number, c: readonly [number, number, number]) => {
    if (x < 0 || y < 0 || x >= w || y >= h) {
      return;
    }
    const at = (y * w + x) * 3;
    rgb[at] = c[0];
    rgb[at + 1] = c[1];
    rgb[at + 2] = c[2];
  };
  const bars: readonly (readonly [number, number, number])[] = [
    [255, 255, 255],
    [255, 255, 0],
    [0, 255, 255],
    [0, 255, 0],
    [255, 0, 255],
    [255, 0, 0],
    [0, 0, 255],
    [0, 0, 0],
  ];
  for (let y = 0; y < 64; y++) {
    for (let x = 0; x < w; x++) {
      put(x, y, bars[Math.trunc((x * bars.length) / w)] ?? [0, 0, 0]);
    }
  }
  for (let y = 64; y < 96; y++) {
    for (let x = 0; x < w; x++) {
      const on = ((x >> 2) + (y >> 2)) % 2 === 0;
      put(x, y, on ? [200, 200, 200] : [40, 40, 40]);
    }
  }
  const cam = s.camera;
  if (cam && cam.width > 0 && cam.height > 0) {
    // the live camera over the top 96 rows: the largest centred window of their aspect, nearest pixels
    const ch = 96;
    const cw = Math.min(cam.width, Math.floor((cam.height * w) / ch));
    const chh = Math.min(cam.height, Math.floor((cam.width * ch) / w));
    const x0 = Math.floor((cam.width - cw) / 2);
    const y0 = Math.floor((cam.height - chh) / 2);
    for (let y = 0; y < ch; y++) {
      for (let x = 0; x < w; x++) {
        const sx = x0 + Math.floor((x * cw) / w);
        const sy = y0 + Math.floor((y * chh) / ch);
        const at = (sy * cam.width + sx) * 4;
        put(x, y, [cam.rgba[at] ?? 0, cam.rgba[at + 1] ?? 0, cam.rgba[at + 2] ?? 0]);
      }
    }
  }
  // a bar that moves with the pictures: the screen is alive
  const at = (s.frame * 4) % w;
  for (let y = 96; y < 100; y++) {
    for (let x = at; x < at + 16; x++) {
      put(x % w, y, [255, 128, 0]);
    }
  }
  const text = s.text.toUpperCase().slice(0, 15);
  for (let i = 0; i < text.length; i++) {
    const g = GLYPHS[text.charAt(i)] ?? GLYPHS["-"] ?? [];
    for (let gy = 0; gy < 5; gy++) {
      for (let gx = 0; gx < 3; gx++) {
        if (((g[gy] ?? 0) >> (2 - gx)) & 1) {
          for (let k = 0; k < 4; k++) {
            put(4 + i * 8 + gx * 2 + (k & 1), 106 + gy * 2 + (k >> 1), [255, 255, 255]);
          }
        }
      }
    }
  }
  return rgb;
}

/** RGB (`w × h × 3`) as the core draws it into a canvas: RGBA, `scale` times larger each way, dimmed to `dimPct` %. */
export function render(rgb: Uint8Array, w: number, h: number, scale: number, dimPct: number): Picture {
  const s = Math.min(MAX_SCALE, Math.max(1, Math.trunc(scale)));
  const out = new Uint8ClampedArray(w * s * h * s * 4);
  const dim = (v: number) => (dimPct >= 100 ? v : Math.trunc((v * dimPct) / 100));
  const row = w * s * 4;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const at = (y * w + x) * 3;
      const r = dim(rgb[at] ?? 0);
      const g = dim(rgb[at + 1] ?? 0);
      const b = dim(rgb[at + 2] ?? 0);
      for (let dy = 0; dy < s; dy++) {
        for (let dx = 0; dx < s; dx++) {
          const o = (y * s + dy) * row + (x * s + dx) * 4;
          out[o] = r;
          out[o + 1] = g;
          out[o + 2] = b;
          out[o + 3] = 255;
        }
      }
    }
  }
  return { width: w * s, height: h * s, rgba: out };
}

/** A picture as a 24-bit BMP (the mock's screenshot: no PNG encoder in the page). */
export function bmp(p: Picture): Blob {
  const row = Math.ceil((p.width * 3) / 4) * 4;
  const size = 54 + row * p.height;
  const b = new Uint8Array(size);
  const v = new DataView(b.buffer);
  b[0] = 0x42;
  b[1] = 0x4d;
  v.setUint32(2, size, true);
  v.setUint32(10, 54, true);
  v.setUint32(14, 40, true);
  v.setInt32(18, p.width, true);
  v.setInt32(22, -p.height, true); // top-down
  v.setUint16(26, 1, true);
  v.setUint16(28, 24, true);
  v.setUint32(34, row * p.height, true);
  for (let y = 0; y < p.height; y++) {
    for (let x = 0; x < p.width; x++) {
      const i = (y * p.width + x) * 4;
      const o = 54 + y * row + x * 3;
      b[o] = p.rgba[i + 2] ?? 0;
      b[o + 1] = p.rgba[i + 1] ?? 0;
      b[o + 2] = p.rgba[i] ?? 0;
    }
  }
  return new Blob([b], { type: "image/bmp" });
}
