// SPDX-License-Identifier: MPL-2.0
// A look's name in the menus: its kind's, never the picture's title; among several of a kind, what tells them apart. A
// picture's credit line, and what a picture is called beside it.

import { describe, expect, it } from "vitest";

import type { Skin } from "../../core/types";
import {
  DRAWING_NAME,
  genericLookValue,
  LOOK_NAMES,
  lookName,
  lookOf,
  lookTitle,
  lookValue,
  photoCredit,
  pictureWord,
} from "./looks";

type Named = Pick<Skin, "kind" | "package" | "id" | "installed" | "title" | "package_title">;
const photo: Named = {
  kind: "picture",
  package: "rh-20",
  id: "grey",
  installed: false,
  title: "Dark grey",
  package_title: "the dark grey Nokia 6220 from the front: Nokia's press photo, 2003",
};
/** The built-in Generic skin (no package's). */
const drawn: Named = {
  kind: "generic",
  package: "",
  id: "generic",
  installed: false,
  title: "",
  package_title: "a drawn phone",
};

describe("a look's name", () => {
  it("is its kind's: Phone photo, Generic", () => {
    expect(LOOK_NAMES).toEqual({ photo: "Phone photo", drawn: "Generic" });
    const skins = [photo, drawn];
    expect(skins.map((s) => lookName(s, skins))).toEqual(["Phone photo", "Generic"]);
    // alone, or not listed among the phone's: the same
    expect(lookName(photo, [])).toBe("Phone photo");
    expect(lookName(drawn, [drawn])).toBe("Generic");
  });

  it("is a drawing's where the look's picture is an SVG drawing, a photo's where it is a photo", () => {
    const svg = { ...photo, package: "demo-svg", views: [{ format: "svg" as const }] };
    expect(lookName(svg, [svg])).toBe(DRAWING_NAME);
    expect(lookName({ ...photo, views: [{ format: "webp" as const }] }, [])).toBe("Phone photo");
    // beside a photo of the phone of the same title: told apart as two of a kind, by its package
    expect(lookName(svg, [photo, svg])).toBe(`${DRAWING_NAME} — demo-svg`);
  });

  it("keeps the package's title for the tooltip, and says there whether the person installed it", () => {
    expect(lookTitle(photo)).toBe("the dark grey Nokia 6220 from the front: Nokia's press photo, 2003");
    expect(lookTitle({ ...photo, installed: true })).toBe(
      "the dark grey Nokia 6220 from the front: Nokia's press photo, 2003 (installed)",
    );
  });

  it("adds only what tells two of a kind apart; one of a kind is never suffixed", () => {
    const mine: Named = { ...photo, package: "my-6220", id: "main", installed: true, title: "" };
    const skins = [photo, mine, drawn];
    expect(skins.map((s) => lookName(s, skins))).toEqual(["Phone photo", "Phone photo — installed", "Generic"]);
    // two installed photos with no title of their own: each its package's id; the built-in one, still the only one
    // built in, plain
    const other: Named = { ...mine, package: "back" };
    const three = [photo, mine, other, drawn];
    expect(three.map((s) => lookName(s, three))).toEqual([
      "Phone photo",
      "Phone photo — my-6220",
      "Phone photo — back",
      "Generic",
    ]);
    // two built in, of one package: by their own titles
    const red: Named = { ...photo, id: "red", title: "Red" };
    const two = [photo, red, drawn];
    expect(two.map((s) => lookName(s, two))).toEqual(["Phone photo — Dark grey", "Phone photo — Red", "Generic"]);
    // Generic palettes with no title: by their packages; the built-in Generic phone, which has none, plain
    const blue: Named = { ...drawn, package: "drawn-blue", id: "main" };
    const green: Named = { ...drawn, package: "drawn-green", id: "main" };
    const palettes = [photo, drawn, blue, green];
    expect(palettes.map((s) => lookName(s, palettes))).toEqual([
      "Phone photo",
      "Generic",
      "Generic — drawn-blue",
      "Generic — drawn-green",
    ]);
  });

  it("tells a copy of a built-in skin from it, and two copies from each other", () => {
    const pink: Named = { ...photo, id: "pink", title: "Pink" };
    const copy = (p: string): Named[] => [photo, pink].map((s) => ({ ...s, package: p, installed: true }));
    const names = (skins: Named[]): string[] => skins.map((s) => lookName(s, skins));
    expect(names([photo, pink, ...copy("rh-20-copy")])).toEqual([
      "Phone photo — Dark grey",
      "Phone photo — Pink",
      "Phone photo — Dark grey, installed",
      "Phone photo — Pink, installed",
    ]);
    expect(names([photo, pink, ...copy("one"), ...copy("two")]).slice(2)).toEqual([
      "Phone photo — Dark grey, one",
      "Phone photo — Pink, one",
      "Phone photo — Dark grey, two",
      "Phone photo — Pink, two",
    ]);
  });

  it("is a look and a skin's reference as one value, read back", () => {
    expect(lookValue(photo)).toBe("photo:rh-20/grey");
    expect(lookValue(drawn)).toBe("drawn:generic");
    expect(lookOf("drawn:generic")).toEqual({ look: "drawn", skin: "generic" });
    expect(lookOf("photo:rh-20/grey")).toEqual({ look: "photo", skin: "rh-20/grey" });
    expect(lookOf("drawn:")).toEqual({ look: "drawn", skin: "" });
    // before a phone is identified: the look's kind alone
    expect(genericLookValue("photo")).toBe("photo:");
    expect(lookOf(genericLookValue("drawn"))).toEqual({ look: "drawn", skin: "" });
  });
});

describe("a picture's credit", () => {
  it("is its credit line, its year in it where known", () => {
    expect(photoCredit({ credit: "Nokia press image, 2003" })).toBe("Nokia press image, 2003");
    // the shell sends a credit none records as ""
    expect(photoCredit({ credit: "" })).toBe("");
    expect(photoCredit({ credit: "  " })).toBe("");
  });

  it("is a drawing's where the picture is an SVG file, else a photo's", () => {
    expect(pictureWord({ format: "svg" })).toBe("Drawing");
    expect(pictureWord({ format: "webp" })).toBe("Photo");
    expect(pictureWord({ format: "jpeg" })).toBe("Photo");
  });
});
