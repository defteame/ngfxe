// SPDX-License-Identifier: MPL-2.0
// A synthetic live camera for the tests: frames of a moving pattern — red on the left half, blue on the right, a green
// square crossing them a step a frame — through the same path as a stream's frames.

import type { CameraSource, RgbaFrame } from "../src/index.ts";

/** A camera of a moving pattern, and the sizes the core asked it for. */
export interface PatternCamera extends CameraSource {
  /** The sizes asked, in order. */
  readonly asked: [number, number][];
}

/** A pattern camera of `w × h` pixels. */
export function patternCamera(w = 64, h = 48, name = "Pattern camera"): PatternCamera {
  const asked: [number, number][] = [];
  let t = 0;
  return {
    name,
    description: `${w} × ${h}, synthetic`,
    asked,
    frame(width: number, height: number): Promise<RgbaFrame | null> {
      asked.push([width, height]);
      const px = new Uint8Array(w * h * 4);
      const side = Math.max(1, Math.floor(h / 6));
      const at = (t++ * 4) % Math.max(1, w - side);
      for (let y = 0; y < h; y++) {
        for (let x = 0; x < w; x++) {
          const o = (y * w + x) * 4;
          const square = x >= at && x < at + side && y >= side && y < 2 * side;
          const left = x < w / 2;
          px[o] = square ? 0 : left ? 255 : 0;
          px[o + 1] = square ? 255 : 0;
          px[o + 2] = square ? 0 : left ? 0 : 255;
          px[o + 3] = 255;
        }
      }
      return Promise.resolve({ width: w, height: h, pixels: px.buffer });
    },
  };
}
