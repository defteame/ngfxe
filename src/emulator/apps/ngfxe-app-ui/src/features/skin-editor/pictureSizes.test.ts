// SPDX-License-Identifier: MPL-2.0
// The pictures' sizes as they load (`./pictureSizes.ts`): an SVG drawing's by its viewBox, from a data URL's text,
// base64 or not; a picture that does not load in time left out.

import { describe, expect, it } from "vitest";

import { measurePicture, measurePictures } from "./pictureSizes";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 624 1020"><rect width="10" height="10"/></svg>';

describe("the pictures' sizes", () => {
  it("measures an SVG drawing by its viewBox, its data URL's text escaped or in base64", async () => {
    expect(await measurePicture("front.svg", `data:image/svg+xml;charset=utf-8,${encodeURIComponent(SVG)}`)).toEqual([
      624, 1020,
    ]);
    expect(await measurePicture("front.svg", `data:image/svg+xml;base64,${btoa(SVG)}`)).toEqual([624, 1020]);
  });

  it("leaves out a picture of no size it can read, or that does not load in time", async () => {
    const sizes = await measurePictures(
      {
        "front.svg": `data:image/svg+xml,${encodeURIComponent(SVG)}`,
        "back.svg": "data:image/svg+xml,%3Csvg%2F%3E",
        "left.webp": "data:image/webp;base64,AAAA",
      },
      50,
    );
    expect(sizes).toEqual({ "front.svg": [624, 1020] });
  });
});
