// SPDX-License-Identifier: MPL-2.0
// A new skin as *New skin…* makes it: its id from its name, none taken; its name's rule; and its manifest, the smallest
// the format takes, from a photo (the whole picture its front's frame, credited as the person's own, the file named by
// its format) or in colours (a generic look), its check passing.

import type { Skin5Package } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { checkDemoSkin } from "../../core/mockSkinCheck";
import { OWN_PHOTO_CREDIT, newSkin, newSkinId, newSkinTitleRefusal } from "./newSkin";

const PHOTO = { bytes: new Uint8Array([1, 2, 3]), format: "jpeg" as const, size: [480, 1020] as const };

describe("a new skin", () => {
  it("takes its id from its name's words, none the library has", () => {
    expect(newSkinId("My blue 6220", [])).toBe("my-blue-6220");
    expect(newSkinId("  Café — noir!  ", [])).toBe("cafe-noir");
    expect(newSkinId("***", [])).toBe("my-skin");
    expect(newSkinId("Generic", [])).toBe("generic-skin");
    expect(newSkinId("My skin", ["my-skin", "my-skin-2"])).toBe("my-skin-3");
    // at most the format's length, with room for a number after it
    const long = newSkinId("a".repeat(100), []);
    expect(long.length).toBeLessThanOrEqual(60);
    expect(newSkinId("a".repeat(100), [long])).toBe(`${long}-2`);
  });

  it("needs a name of one line, at most 120 characters", () => {
    expect(newSkinTitleRefusal("My phone")).toBeNull();
    expect(newSkinTitleRefusal("   ")).toBe("A skin needs a name.");
    expect(newSkinTitleRefusal("two\nlines")).toBe("A skin's name is one line.");
    expect(newSkinTitleRefusal("x".repeat(121))).toBe("A skin's name is 120 characters at most.");
  });

  it("from a photo: one picture look, its front the whole photo, credited as the person's own", () => {
    const made = newSkin({ title: " My 6220 ", product: "RH-20", start: { kind: "photo", picture: PHOTO } }, "my-6220");
    const m = JSON.parse(made.manifest) as Skin5Package;
    expect(m).toEqual({
      schema: "ngfxe.skin/5",
      id: "my-6220",
      title: "My 6220",
      version: 1,
      author: "Me",
      fits: ["RH-20"],
      looks: [
        {
          kind: "picture",
          id: "photo",
          title: "Photo",
          views: [
            {
              side: "front",
              picture: { file: "front.jpg", credit: OWN_PHOTO_CREDIT },
              frame: [0, 0, 480, 1020],
            },
          ],
        },
      ],
    });
    // the photo's bytes under the file's name
    expect(made.files).toEqual([{ name: "front.jpg", bytes: PHOTO.bytes }]);
    // no error in the demo's check of it: its keys and screens are to be placed
    expect(checkDemoSkin(made.manifest).findings.filter((f) => f.error)).toEqual([]);
  });

  it("in colours: one generic look in the app's own colours, no file", () => {
    const made = newSkin({ title: "Plain", product: "AB-12", start: { kind: "colours" } }, "plain");
    const m = JSON.parse(made.manifest) as Skin5Package;
    expect(m.looks).toEqual([{ kind: "generic", id: "colours", title: "Colours", colours: {} }]);
    expect(m.fits).toEqual(["AB-12"]);
    expect(made.files).toEqual([]);
    expect(checkDemoSkin(made.manifest).findings.filter((f) => f.error)).toEqual([]);
  });

  it("names a photo's file by its format", () => {
    for (const [format, file] of [
      ["png", "front.png"],
      ["webp", "front.webp"],
      ["svg", "front.svg"],
    ] as const) {
      const made = newSkin(
        { title: "x", product: "AB-12", start: { kind: "photo", picture: { ...PHOTO, format } } },
        "x",
      );
      expect(made.files.map((f) => f.name)).toEqual([file]);
    }
  });
});
