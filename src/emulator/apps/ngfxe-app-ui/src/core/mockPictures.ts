// SPDX-License-Identifier: MPL-2.0
// The pictures the demo phone holds, drawn as they are asked for: photos and pictures on a canvas, and the formats no
// canvas writes (an animated GIF, a Windows bitmap, a wireless bitmap) byte by byte. Where the page has no canvas (the
// unit tests), a file of the right kind and length with nothing in it.

/** A repeatable sequence of numbers from 0 to 1. */
function numbers(seed: number): () => number {
  let s = (seed + 1) * 2_654_435_761;
  return () => {
    s = (s ^ (s >>> 15)) >>> 0;
    s = Math.imul(s, 2_246_822_519) >>> 0;
    s = (s ^ (s >>> 13)) >>> 0;
    return s / 2 ** 32;
  };
}

type Pen = CanvasRenderingContext2D;

function canvasOf(width: number, height: number, draw: (on: Pen) => void): HTMLCanvasElement | null {
  const c = document.createElement("canvas");
  c.width = width;
  c.height = height;
  const on = c.getContext("2d");
  if (on === null) return null;
  draw(on);
  return c;
}

function written(c: HTMLCanvasElement | null, type: string, quality?: number): Promise<Blob> {
  return new Promise((ok) => {
    if (c === null) ok(new Blob([new Uint8Array(64)], { type }));
    else
      c.toBlob(
        (b) => {
          ok(b ?? new Blob([], { type }));
        },
        type,
        quality,
      );
  });
}

type Rgb = readonly [number, number, number];

const colour = (c: Rgb) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
const between = (a: Rgb, b: Rgb, t: number): Rgb => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
  a[2] + (b[2] - a[2]) * t,
];

/** A landscape, another for each seed: the sky and its sun, hills, and a camera phone's noise. */
function landscape(on: Pen, w: number, h: number, seed: number): void {
  const next = numbers(seed);
  const blue = next();
  const evening = next() > 0.6;
  const sky = on.createLinearGradient(0, 0, 0, h * 0.7);
  sky.addColorStop(
    0,
    colour(evening ? between([31, 60, 122], [70, 40, 120], blue) : between([60, 160, 220], [80, 90, 210], blue)),
  );
  sky.addColorStop(1, colour(evening ? [242, 150, 90] : [195, 228, 240]));
  on.fillStyle = sky;
  on.fillRect(0, 0, w, h);
  on.fillStyle = colour(evening ? [255, 205, 128] : [255, 249, 214]);
  on.beginPath();
  on.arc(w * (0.2 + 0.6 * next()), h * (0.18 + 0.25 * next()), h * 0.08, 0, 7);
  on.fill();
  for (let layer = 0; layer < 3; layer++) {
    on.fillStyle = colour(between([90, 165, 80], [25, 85, 55], (layer + next() * 0.6) / 2.6));
    const base = h * (0.5 + layer * 0.13);
    const [a, b, c] = [next() * 6, next() * 6, 1.5 + next() * 2];
    on.beginPath();
    on.moveTo(0, h);
    for (let x = 0; x <= w; x += 4) {
      const t = (x / w) * c;
      on.lineTo(x, base - h * 0.1 * Math.sin(t * 2 + a) - h * 0.05 * Math.sin(t * 5 + b));
    }
    on.lineTo(w, h);
    on.fill();
  }
  on.globalAlpha = 0.05;
  for (let i = 0; i < (w * h) / 60; i++) {
    on.fillStyle = next() > 0.5 ? "white" : "black";
    on.fillRect(Math.floor(next() * w), Math.floor(next() * h), 1, 1);
  }
  on.globalAlpha = 1;
}

export function photo(width: number, height: number, seed: number): Promise<Blob> {
  return written(
    canvasOf(width, height, (on) => {
      landscape(on, width, height, seed);
    }),
    "image/jpeg",
    0.8,
  );
}

const BALLOONS: readonly Rgb[] = [
  [220, 50, 60],
  [240, 170, 30],
  [40, 130, 220],
  [60, 170, 80],
  [150, 60, 200],
];

/** A small clip of the drawn kind the phones came with, on nothing: a balloon. */
export function clipArt(width: number, height: number, seed: number): Promise<Blob> {
  return written(
    canvasOf(width, height, (on) => {
      const next = numbers(seed);
      for (let i = 0; i < 3; i++) {
        const [x, y, r] = [width * (0.25 + 0.25 * i), height * (0.3 + 0.15 * next()), height * 0.17];
        on.strokeStyle = "black";
        on.beginPath();
        on.moveTo(x, y + r);
        on.lineTo(width / 2, height * 0.95);
        on.stroke();
        on.fillStyle = colour(BALLOONS[Math.floor(next() * BALLOONS.length)] ?? [0, 0, 0]);
        on.beginPath();
        on.ellipse(x, y, r * 0.85, r, 0, 0, 7);
        on.fill();
        on.stroke();
      }
    }),
    "image/png",
  );
}

/** An app's icon as the phones' were drawn: a few pixels a side, on nothing, a shape of one colour with a light edge. */
export function iconPng(side: number, seed: number): Promise<Blob> {
  return written(
    canvasOf(side, side, (on) => {
      const next = numbers(seed + 7);
      const own = BALLOONS[seed % BALLOONS.length] ?? [0, 0, 0];
      for (let y = 1; y < side - 1; y++) {
        for (let x = 1; x < side - 1; x++) {
          const [dx, dy] = [(2 * x + 1) / side - 1, (2 * y + 1) / side - 1];
          const far = seed % 2 === 0 ? Math.hypot(dx, dy) : Math.abs(dx) + Math.abs(dy) * 0.8;
          if (far > 0.95) continue;
          on.fillStyle = colour(
            far > 0.75 ? between(own, [255, 255, 255], 0.6) : between(own, [0, 0, 0], next() * 0.25),
          );
          on.fillRect(x, y, 1, 1);
        }
      }
    }),
    "image/png",
  );
}

const le16 = (n: number) => [n & 0xff, (n >> 8) & 0xff];
const le32 = (n: number) => [...le16(n & 0xffff), ...le16(n >>> 16)];

/** A GIF of `frames`, each a picture of palette numbers (0 to 7), `ms` each; the codes stored, none packed. */
export function gifOf(
  width: number,
  height: number,
  palette: readonly Rgb[],
  frames: readonly Uint8Array[],
  ms: number,
): Uint8Array<ArrayBuffer> {
  const out: number[] = [...new TextEncoder().encode("GIF89a"), ...le16(width), ...le16(height), 0xf2, 0, 0];
  for (let i = 0; i < 8; i++) out.push(...(palette[i] ?? [0, 0, 0]));
  if (frames.length > 1) out.push(0x21, 0xff, 11, ...new TextEncoder().encode("NETSCAPE2.0"), 3, 1, 0, 0, 0);
  for (const pixels of frames) {
    out.push(0x21, 0xf9, 4, 0, ...le16(Math.round(ms / 10)), 0, 0);
    out.push(0x2c, 0, 0, 0, 0, ...le16(width), ...le16(height), 0, 3);
    // codes of four bits: eight colours, a clear (8) before the table would need a fifth bit, the end (9)
    const codes: number[] = [];
    pixels.forEach((p, i) => {
      if (i % 6 === 0) codes.push(8);
      codes.push(p & 7);
    });
    codes.push(9);
    const bytes: number[] = [];
    for (let i = 0; i < codes.length; i += 2) bytes.push((codes[i] ?? 0) | ((codes[i + 1] ?? 0) << 4));
    for (let i = 0; i < bytes.length; i += 255) {
      const block = bytes.slice(i, i + 255);
      out.push(block.length, ...block);
    }
    out.push(0);
  }
  out.push(0x3b);
  return new Uint8Array(out);
}

const DAY: readonly Rgb[] = [
  [255, 255, 255],
  [0, 0, 0],
  [90, 170, 240],
  [250, 210, 60],
  [60, 150, 70],
  [220, 60, 60],
  [140, 90, 50],
  [200, 225, 250],
];

/** A sun going over a field, in ten pictures. */
export function sunGif(width: number, height: number, frames = 10): Blob {
  const pictures = Array.from({ length: frames }, (_, n) => {
    const px = new Uint8Array(width * height);
    const a = Math.PI * ((n + 0.5) / frames);
    const [sx, sy] = [width * (0.5 - 0.42 * Math.cos(a)), height * (0.75 - 0.55 * Math.sin(a))];
    for (let y = 0; y < height; y++)
      for (let x = 0; x < width; x++) {
        const d = Math.hypot(x - sx, y - sy);
        px[y * width + x] = y > height * 0.72 ? 4 : d < height * 0.12 ? 3 : y > height * 0.45 ? 7 : 2;
      }
    return px;
  });
  return new Blob([gifOf(width, height, DAY, pictures, 150)], { type: "image/gif" });
}

/** A house under a Windows bitmap's own order: rows from the bottom, blue first, padded to four bytes. */
export function houseBmp(width: number, height: number): Blob {
  const row = (width * 3 + 3) & ~3;
  const px = new Uint8Array(row * height);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const wall = x > width * 0.25 && x < width * 0.75 && y < height * 0.5;
      const roof = y >= height * 0.5 && Math.abs(x - width / 2) < (height * 0.85 - y) * 0.9;
      const [r, g, b] = (roof ? DAY[5] : wall ? DAY[3] : y < height * 0.12 ? DAY[4] : DAY[2]) ?? [0, 0, 0];
      px.set([b, g, r], y * row + x * 3);
    }
  const head = [0x42, 0x4d, ...le32(54 + px.length), 0, 0, 0, 0, ...le32(54)];
  const info = [...le32(40), ...le32(width), ...le32(height), 1, 0, 24, 0, ...le32(0), ...le32(px.length)];
  return new Blob([new Uint8Array([...head, ...info, ...new Array<number>(16).fill(0)]), px], { type: "image/bmp" });
}

/** A wireless bitmap: a black ring on white, a bit a pixel (1 white). */
export function ringWbmp(width: number, height: number): Blob {
  const row = Math.ceil(width / 8);
  const px = new Uint8Array(row * height);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const d = Math.abs(Math.hypot(x - width / 2, (y - height / 2) * 1.2) - height * 0.35);
      if (d > 3) px[y * row + (x >> 3)] = (px[y * row + (x >> 3)] ?? 0) | (0x80 >> (x & 7));
    }
  return new Blob([new Uint8Array([0, 0, width, height]), px], { type: "image/vnd.wap.wbmp" });
}
