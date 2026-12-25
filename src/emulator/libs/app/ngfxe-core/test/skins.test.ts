// SPDX-License-Identifier: MPL-2.0
// A skin's picture as a page fetches it (a built-in raster picture a lossless WebP cutout, a drawing an SVG file; a
// view's picture under its package's folder) and the skin a look and the options' reference choose: `package/look`, a
// package's id for its first look, an id a renamed package had.

import { describe, expect, it } from "vitest";

import type { Skin, SkinView } from "../src/generated/protocol.ts";
import { CARD_HEIGHT, skinCard, skinFor, skinImageUrl, skinRef } from "../src/index.ts";

function view(
  file: string,
  side: SkinView["side"] = "front",
  screens = [{ display: 0, rect: [1, 2, 3, 4] }],
): SkinView {
  return {
    id: side,
    side,
    poses: [],
    title: "",
    credit: "",
    file,
    sha256: "",
    bytes: 0,
    format: "png",
    size: [10, 10],
    frame: [0, 0, 10, 10],
    scale: null,
    screens: screens.map((s) => ({ ...s, rect: s.rect as [number, number, number, number], rotate: 0 })),
    keys: [],
    moves: [],
  };
}

function skin(pkg: string, id = "main", kind: Skin["kind"] = "picture", views: SkinView[] = []): Skin {
  return {
    package: pkg,
    id,
    kind,
    installed: false,
    title: "",
    package_title: "",
    swatch: null,
    views,
    colours: [],
  };
}

describe("skinImageUrl", () => {
  it("gives a view's picture as it is, under its package's folder", () => {
    const s = skin("rh-20", "grey");
    expect(skinImageUrl(s, view("grey-front.webp"))).toBe("skins/rh-20/grey-front.webp");
    expect(skinImageUrl(skin("my-skin"), view("front.jpg"))).toBe("skins/my-skin/front.jpg");
    expect(skinImageUrl(skin("rm-37", "blue"), view("blue-front.webp"), "/static/skins")).toBe(
      "/static/skins/rm-37/blue-front.webp",
    );
    expect(skinImageUrl(skin("a"), view("b.v2.png"), "")).toBe("a/b.v2.png");
  });
});

describe("skinCard", () => {
  it("names a front picture's small copy beside it, and its size as a part of the picture's", () => {
    const c = skinCard("grey-front.webp", [40, 60, 520, 2 * CARD_HEIGHT]);
    expect(c).toEqual({ file: "card/grey-front.webp", scale: 0.5 });
    expect(skinImageUrl(skin("rh-20", "grey"), c ?? view(""))).toBe("skins/rh-20/card/grey-front.webp");
  });
  it("has none of a drawing, nor of a phone no taller than the copy", () => {
    expect(skinCard("front.svg", [40, 60, 520, 1280])).toBeNull();
    expect(skinCard("front.webp", [0, 0, 200, CARD_HEIGHT])).toBeNull();
  });
});

describe("skinFor", () => {
  const face = {
    skins: [
      skin("p1", "grey", "picture"),
      skin("p1", "red"),
      skin("p2"),
      skin("d1", "main", "generic"),
      skin("d2", "main", "generic"),
    ],
  };
  it("takes the skin the options name, of the look's kind, else the look's first", () => {
    expect(skinFor(face, "photo", "")?.id).toBe("grey");
    expect(skinFor(face, "photo", "p1/red")?.id).toBe("red");
    expect(skinRef(skinFor(face, "photo", "p2") ?? skin("none"))).toBe("p2/main");
    expect(skinFor(face, "photo", "d2")?.package).toBe("p1");
    expect(skinFor(face, "photo", "gone")?.id).toBe("grey");
    expect(skinFor(face, "drawn", "d2")?.package).toBe("d2");
    expect(skinFor(face, "drawn", "d2/main")?.package).toBe("d2");
    expect(skinFor(face, "drawn", "")?.package).toBe("d1");
    expect(skinFor({ skins: [skin("d1", "main", "generic")] }, "photo", "")).toBeNull();
  });
  it("reads a package's id as its first skin", () => {
    expect(skinRef(skinFor(face, "photo", "p1") ?? skin("none"))).toBe("p1/grey");
    expect(skinFor(face, "photo", "p1/red")?.id).toBe("red");
  });
});

describe("the built-in Generic skin", () => {
  it("is `generic`, the look's first Generic skin", () => {
    const generic = skin("", "generic", "generic");
    const palette = skin("my-palette", "main", "generic");
    const f = { skins: [skin("p1", "grey", "picture"), generic, palette] };
    expect(skinRef(generic)).toBe("generic");
    expect(skinFor(f, "drawn", "")).toBe(generic);
    expect(skinFor(f, "drawn", "generic")).toBe(generic);
    expect(skinFor(f, "drawn", "my-palette")).toBe(palette);
  });
});
