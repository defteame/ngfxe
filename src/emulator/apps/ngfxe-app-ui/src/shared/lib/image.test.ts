// SPDX-License-Identifier: MPL-2.0
// A picture decoded: the image once it loads, none where it fails or the page has no images.

import { afterEach, expect, it, vi } from "vitest";

import { loadImage } from "./image";

/** An `Image` that loads every URL but `bad:`, as the browser's says it. */
class FakeImage {
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  set src(url: string) {
    setTimeout(() => {
      if (url.startsWith("bad:")) this.onerror?.();
      else this.onload?.();
    }, 0);
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it("gives the image once it loads, null where it does not", async () => {
  vi.stubGlobal("Image", FakeImage);
  expect(await loadImage("good:a")).toBeInstanceOf(FakeImage);
  expect(await loadImage("bad:a")).toBeNull();
});

it("gives null where the page has no images", async () => {
  vi.stubGlobal("Image", undefined);
  expect(await loadImage("good:a")).toBeNull();
});
