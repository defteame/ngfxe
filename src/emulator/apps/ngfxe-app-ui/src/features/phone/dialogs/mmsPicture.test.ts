// SPDX-License-Identifier: MPL-2.0
// A picture's fitting for a multimedia message, its arithmetic: within 640 × 480 with its shape kept, a `data:` URL's
// octets, and the tries — the quality lowered, then the size — until one fits the core's bound.

import { describe, expect, it } from "vitest";

import { ATTEMPTS, dataUrlOctets, fitPicture, fitWithin, PICTURE_MAX } from "./mmsPicture";

/** A `data:` URL of `n` octets (its base64 padded as RFC 4648 pads it). */
function urlOf(n: number): string {
  const full = Math.floor(n / 3) * 4;
  const rest = n % 3;
  return `data:image/jpeg;base64,${"A".repeat(full)}${rest === 0 ? "" : rest === 1 ? "AA==" : "AAA="}`;
}

describe("a picture for a multimedia message", () => {
  it("is drawn within 640 × 480, its shape kept, never larger than it is", () => {
    expect(fitWithin(1280, 960)).toEqual({ width: 640, height: 480 });
    expect(fitWithin(4000, 3000)).toEqual({ width: 640, height: 480 });
    // tall: the height bounds it
    expect(fitWithin(480, 1000)).toEqual({ width: 230, height: 480 });
    // wide: the width does
    expect(fitWithin(2000, 500)).toEqual({ width: 640, height: 160 });
    expect(fitWithin(100, 50)).toEqual({ width: 100, height: 50 });
    // a sliver keeps a pixel; no size, none
    expect(fitWithin(10_000, 1)).toEqual({ width: 640, height: 1 });
    expect(fitWithin(0, 10)).toEqual({ width: 0, height: 0 });
  });

  it("counts a data: URL's octets", () => {
    expect(dataUrlOctets("data:image/jpeg;base64,AAAA")).toBe(3);
    expect(dataUrlOctets("data:image/jpeg;base64,QUI=")).toBe(2);
    expect(dataUrlOctets("data:image/jpeg;base64,QQ==")).toBe(1);
    expect(dataUrlOctets(urlOf(PICTURE_MAX))).toBe(PICTURE_MAX);
    expect(dataUrlOctets("data:text/plain,hello")).toBe(5);
    expect(dataUrlOctets("not a URL")).toBe(0);
  });

  it("goes at quality 0.85 when that fits", async () => {
    const tries: number[][] = [];
    const f = await fitPicture(1280, 960, (w, h, q) => {
      tries.push([w, h, q]);
      return urlOf(1000);
    });
    expect(tries).toEqual([[640, 480, 0.85]]);
    expect(f).toEqual({ url: urlOf(1000), width: 640, height: 480, octets: 1000 });
  });

  it("lowers the quality, then the size, until it fits the core's bound", async () => {
    const tries: number[][] = [];
    // a JPEG's octets as the pixels and the quality make them: too large until a quarter of the pixels at 0.55
    const f = await fitPicture(1280, 960, (w, h, q) => {
      tries.push([w, h, q]);
      return urlOf(Math.round(w * h * q * 4));
    });
    expect(tries).toEqual([
      [640, 480, 0.85],
      [640, 480, 0.7],
      [640, 480, 0.55],
      [480, 360, 0.55],
      [320, 240, 0.55],
    ]);
    expect(f?.width).toBe(320);
    expect(f?.octets).toBeLessThanOrEqual(PICTURE_MAX);
  });

  it("gives up when even the smallest try is too large, or the picture has no size", async () => {
    const tries: number[][] = [];
    expect(
      await fitPicture(800, 600, (w, h, q) => {
        tries.push([w, h, q]);
        return urlOf(PICTURE_MAX + 1);
      }),
    ).toBeNull();
    expect(tries).toHaveLength(ATTEMPTS.length);
    expect(tries.at(-1)).toEqual([160, 120, 0.5]);
    expect(await fitPicture(0, 0, () => urlOf(1))).toBeNull();
  });
});
