// SPDX-License-Identifier: MPL-2.0
// A picture for a logo or a picture message (*Incoming text message…*), drawn in the page in black and white at the size
// the phone takes: its shape kept, in the middle, on white. What goes is its dots, a bit each, in hexadecimal digits; the
// preview is the same dots.

import { decode, whiten } from "./mmsPicture";

/** A picture in dots: what goes, and its `data:` URL to show. */
export interface Dots {
  digits: string;
  url: string;
}

/** The dots of a picture's pixels (`data`: red, green, blue and alpha, row by row), as the network takes them: a dot a
 *  bit from the left, the dark ones set, in hexadecimal digits. A row is a whole number of digits. */
export function digitsOf(data: ArrayLike<number>): string {
  let digits = "";
  for (let at = 0; at < data.length; at += 16) {
    let four = 0;
    for (let k = at; k < at + 16; k += 4) four = four * 2 + (dark(data, k) ? 1 : 0);
    digits += four.toString(16);
  }
  return digits;
}

/** Whether the pixel at `k` is darker than the middle grey, as the eye weighs the colours (ITU-R BT.601). */
function dark(data: ArrayLike<number>, k: number): boolean {
  return 0.299 * (data[k] ?? 0) + 0.587 * (data[k + 1] ?? 0) + 0.114 * (data[k + 2] ?? 0) < 128;
}

/** A picture file in dots of `size`, across and down (the module's head); rejects with why, in words. */
export async function dotsOf(file: Blob, [width, height]: readonly [number, number]): Promise<Dots> {
  const image = await decode(file);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) throw new Error("Can't resize here");
    if (!(image.width > 0 && image.height > 0)) throw new Error("Not a readable picture");
    whiten(ctx, width, height);
    const s = Math.min(width / image.width, height / image.height);
    const [w, h] = [image.width * s, image.height * s];
    ctx.drawImage(image.source, (width - w) / 2, (height - h) / 2, w, h);
    const pixels = ctx.getImageData(0, 0, width, height);
    for (let k = 0; k < pixels.data.length; k += 4) pixels.data.fill(dark(pixels.data, k) ? 0 : 255, k, k + 3);
    ctx.putImageData(pixels, 0, 0);
    return { digits: digitsOf(pixels.data), url: canvas.toDataURL("image/png") };
  } finally {
    image.close();
  }
}
