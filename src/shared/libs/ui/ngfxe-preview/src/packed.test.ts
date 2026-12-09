// SPDX-License-Identifier: MPL-2.0
// A picture a host decoded: its facts and frames read from its bytes, its refusals in sentences, and the page's own
// decoder where the host has no answer.

import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { hostDecoder, unpack } from "./packed";
import { DAMAGED, NO_PREVIEW, TOO_LARGE } from "./pictures";

/** Two frames of 2 by 1 pixels, each of one value, on a light ground. */
const packed = () => {
  const head = new Uint32Array([2, 1, 3, 2, 2, 100, 250]);
  return new Blob([head, new Uint8Array(8).fill(10), new Uint8Array(8).fill(20)]);
};

const drawn: number[][] = [];
beforeEach(() => {
  drawn.length = 0;
  vi.stubGlobal(
    "ImageData",
    class {
      readonly data: Uint8ClampedArray;
      constructor(data: Uint8ClampedArray) {
        this.data = data;
      }
    },
  );
  vi.stubGlobal("createImageBitmap", (d: ImageData | Blob) => {
    if (!(d instanceof Blob)) drawn.push([...d.data]);
    return Promise.resolve({ width: 2, height: 1, close: () => undefined });
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
});

it("has its facts, each frame's time and its own pixels", async () => {
  const p = await unpack(await packed().arrayBuffer());
  expect(p).toMatchObject({ width: 2, height: 1, loops: 3, cut: false, ground: true, photo: false });
  expect(p.frames.map((f) => f.ms)).toEqual([100, 250]);
  expect(drawn).toEqual([Array(8).fill(10), Array(8).fill(20)]);
});

it("is asked of the host for its kinds alone, refused in a sentence, the page's own decoder left where the host fails", async () => {
  const file = new Blob(["GIF89a"]);
  const asked = vi.fn((): Promise<Blob> | null => Promise.resolve(packed()));
  const decode = hostDecoder(asked);
  expect(decode("jpeg", file)).toBeNull();
  expect(asked).not.toHaveBeenCalled();
  expect((await decode("gif", file))?.frames).toHaveLength(2);
  for (const [word, words] of [
    ["too-large", TOO_LARGE],
    ["damaged", DAMAGED],
    ["kind", NO_PREVIEW],
  ] as const) {
    asked.mockReturnValueOnce(Promise.reject(new Error(word)));
    await expect(decode("gif", file)).rejects.toThrow(words);
  }
  asked.mockReturnValueOnce(Promise.reject(new Error("The helper is gone")));
  expect((await decode("gif", file))?.frames).toHaveLength(1);
  asked.mockReturnValueOnce(Promise.reject(new Error("The helper is gone")));
  await expect(decode("wbmp", file)).rejects.toThrow(NO_PREVIEW);
  asked.mockReturnValueOnce(null);
  expect(decode("gif", file)).toBeNull();
});
