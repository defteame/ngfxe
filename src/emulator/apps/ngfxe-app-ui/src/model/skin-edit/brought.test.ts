// SPDX-License-Identifier: MPL-2.0
// What a save or a draft brings beside its manifest (`./brought.ts`): the new pictures and copies the last saved
// document lacks, each named by the manifest, in file order; a replaced picture brought again, a copy whose name holds
// new bytes brought as a picture, nothing the manifest no longer names.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5View } from "@ngfxe/core";

import { broughtSince } from "./brought";
import { docOf, type NewPicture } from "./document";

/** A view of `side` drawing `file`. */
const view = (side: Skin5View["side"], file: string): Skin5View => ({
  side,
  picture: { file, credit: "the tests" },
  frame: [0, 0, 600, 1400],
});

/** Blue: its front the package's, its back a copy of it, its left a new photo, its right a new drawing. */
function pkg(): Skin5Package {
  return {
    schema: "ngfxe.skin/5",
    id: "nokia-5140",
    title: "Nokia 5140",
    version: 1,
    author: "the tests",
    fits: ["NPL-5"],
    looks: [
      {
        kind: "picture",
        id: "blue",
        title: "Blue",
        views: [
          view("front", "blue-front.webp"),
          view("back", "blue-back.webp"),
          view("left", "blue-left.png"),
          view("right", "blue-right.svg"),
        ],
      },
    ],
  };
}

const photo: NewPicture = { bytes: new Uint8Array([1, 2, 3]), format: "png", size: [600, 1400] };
const drawing: NewPicture = {
  bytes: new TextEncoder().encode('<svg viewBox="0 0 600 1400"/>'),
  format: "svg",
  size: [600, 1400],
};

/** Blue with its new pictures and its copy, as the editor holds it. */
const blue = () =>
  docOf(
    pkg(),
    new Map([
      ["blue-right.svg", drawing],
      ["blue-left.png", photo],
    ]),
    new Set(),
    new Map([["blue-back.webp", "blue-front.webp"]]),
  );

/** Nothing saved but the package as it opened. */
const opened = { pictures: new Map<string, NewPicture>(), copies: new Map<string, string>() };

describe("what a save brings", () => {
  it("every new picture and copy the package lacks, in their files' order, a picture's bytes with its media type", async () => {
    const b = broughtSince(blue(), opened);
    expect(b.files.map((f) => [f.name, f.file.type])).toEqual([
      ["blue-left.png", "image/png"],
      ["blue-right.svg", "image/svg+xml"],
    ]);
    expect(new Uint8Array((await b.files[0]?.file.arrayBuffer()) ?? new ArrayBuffer(0))).toEqual(photo.bytes);
    expect(b.copies).toEqual([{ name: "blue-back.webp", from: "blue-front.webp" }]);
  });

  it("nothing the document last saved holds: the next save brings only what came after", () => {
    const doc = blue();
    expect(broughtSince(doc, doc)).toEqual({ files: [], copies: [] });
    // the left photo replaced since: brought again, the rest not
    const again: NewPicture = { ...photo, bytes: new Uint8Array([9]) };
    const replaced = { ...doc, pictures: new Map([...doc.pictures, ["blue-left.png", again]]) };
    expect(broughtSince(replaced, doc).files.map((f) => f.name)).toEqual(["blue-left.png"]);
    expect(broughtSince(replaced, doc).copies).toEqual([]);
  });

  it("a copy whose name holds new bytes as a picture, and nothing the manifest no longer names", () => {
    const doc = blue();
    const m = pkg();
    const look = m.looks[0];
    if (look?.kind !== "picture") throw new Error("no picture look");
    // the back's copy replaced by new bytes under its name; the left view taken out, its photo still held
    look.views = look.views.filter((v) => v.side !== "left");
    const next = docOf(
      m,
      new Map([...doc.pictures, ["blue-back.webp", { ...photo, format: "webp" as const }]]),
      new Set(),
      doc.copies,
    );
    const b = broughtSince(next, opened);
    expect(b.files.map((f) => f.name)).toEqual(["blue-back.webp", "blue-right.svg"]);
    expect(b.copies).toEqual([]);
  });
});
