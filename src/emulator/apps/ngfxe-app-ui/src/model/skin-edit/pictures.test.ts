// SPDX-License-Identifier: MPL-2.0
// A package's pictures (`./pictures.ts`): a view keyed as the format's lists key it, the export rule's findings in
// words (several views' alike ones as one line), and a picture replaced with the new rights in place of the old.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5PictureLook, Skin5Point, Skin5View } from "@ngfxe/core";
import { SKIN_RULES } from "@ngfxe/core/skin-cases";

import { docOf, viewAt } from "./document";
import {
  exportFindings,
  exportLines,
  isPress,
  newPictureFile,
  pictureFile,
  pictureFormatOf,
  replacePicture,
  svgSize,
  svgViewBox,
  viewKey,
  viewName,
} from "./pictures";

/** A view of `side` (and `pose`) whose picture is `file`, with `rights`. */
function view(side: Skin5View["side"], file: string, rights: Partial<Skin5View["picture"]>, pose?: Skin5View["pose"]) {
  return {
    side,
    ...(pose === undefined ? {} : { pose }),
    picture: { file, credit: "A. Person, 2026", ...rights },
    frame: [0, 0, 100, 200],
  } satisfies Skin5View;
}

function pkg(...looks: Skin5PictureLook[]): Skin5Package {
  return { schema: "ngfxe.skin/5", id: "p", title: "P", version: 1, author: "a", fits: ["XY-1"], looks };
}

const FREE = { licence: "CC-BY-4.0", sources: [{ url: "https://example.org/a.jpg" }] };

const SQUARE: Skin5Point[] = [
  [10, 10],
  [20, 10],
  [20, 20],
];

describe("a /5 package's pictures", () => {
  it("names a view by its side, its pose first on a phone of several, and keys it as the format's lists do", () => {
    expect(viewName({ side: "front" })).toBe("Front");
    expect(viewName({ side: "front", pose: "open" })).toBe("Open · Front");
    expect(viewName({ side: "back", pose: ["closed", "open"] })).toBe("Closed, open · Back");
    expect(viewKey({ side: "front" })).toBe("front");
    expect(viewKey({ side: "front", pose: "open" })).toBe("front@open");
    expect(viewKey({ side: "back", pose: ["closed", "open"] })).toBe("back@closed+open");
  });

  it("lets a package leave with credited pictures under a free licence with a source, and built-in pictures as they are", () => {
    const press = { terms: "Press use only." };
    expect(isPress(press)).toBe(true);
    expect(isPress({ terms: "x", licence: "CC0-1.0" })).toBe(false);
    const doc = docOf(
      pkg({
        kind: "picture",
        id: "a",
        title: "A",
        views: [view("front", "front.webp", FREE), view("back", "back.webp", press)],
      }),
      new Map(),
      new Set(["back.webp"]),
    );
    expect(exportFindings(doc)).toEqual([]);
  });

  it("says in words what keeps each picture in, alike findings of several views one line", () => {
    const doc = docOf(
      pkg(
        {
          kind: "picture",
          id: "a",
          title: "A",
          views: [
            view("front", "f.webp", { credit: " " }, "open"),
            view("back", "b.webp", { terms: "Press use only." }, ["closed", "open"]),
            view("left", "l.webp", { licence: "CC-BY-NC-4.0" }, "open"),
            view("right", "r.webp", { licence: "CC0-1.0" }, "open"),
          ],
        },
        { kind: "picture", id: "b", title: "B", views: [view("front", "g.webp", {})] },
      ),
    );
    const f = exportFindings(doc);
    expect(f.map((x) => [x.name, x.of, x.field])).toEqual([
      ["front@open", "a", "credit"],
      ["front@open", "a", "licence"],
      ["back@closed+open", "a", "licence"],
      ["left@open", "a", "licence"],
      ["right@open", "a", "sources"],
      ["front", "b", "licence"],
    ]);
    expect(f[2]?.words).toMatch(
      /^view `back@closed\+open` of `a`: a press picture is exported only in a built-in skin/,
    );
    expect(f[3]?.rule).toMatch(/^`CC-BY-NC-4.0` is not one of the licences a picture is exported under/);
    const lines = exportLines(f);
    expect(lines[1]).toBe(
      "view `front@open` of `a`: no licence: give it one that allows redistribution, one of CC-BY-4.0, CC-BY-SA-4.0, CC0-1.0, CC-BY-3.0, CC-BY-SA-3.0",
    );
    expect(lines).toHaveLength(6);
  });

  it("asks of a light's own picture what it asks of a view's, naming the light", () => {
    const lit = (rights: object) => ({
      ...view("front", "front.webp", FREE),
      lights: [{ light: "keypad", lit: { file: "lit.webp", credit: "A. Person, 2026", ...rights }, outline: SQUARE }],
    });
    const found = (rights: object, builtin: string[] = []) =>
      exportFindings(
        docOf(pkg({ kind: "picture", id: "a", title: "A", views: [lit(rights)] }), new Map(), new Set(builtin)),
      );
    expect(found(FREE)).toEqual([]);
    expect(found({ terms: "Press use only." }, ["lit.webp"])).toEqual([]);
    expect(found({}).map((f) => [f.file, f.field, f.words.slice(0, 63)])).toEqual([
      ["lit.webp", "licence", "view `front`: the light `keypad`'s picture: no licence: give it"],
    ]);
  });

  it("replaces a picture: a light's own, made for the old one, goes with it", () => {
    const before: Skin5View = {
      ...view("front", "front.webp", FREE),
      lights: [
        { light: "keypad", lit: { file: "lit.webp", ...FREE, credit: "A. Person, 2026" }, outline: SQUARE },
        { light: "torch", glow: 4, outline: SQUARE },
      ],
    };
    const doc = docOf(
      pkg({ kind: "picture", id: "a", title: "A", views: [before] }),
      new Map(),
      new Set(["front.webp", "lit.webp"]),
    );
    const bytes = new Uint8Array([1]);
    const next = replacePicture(
      doc,
      { look: 0, view: 0 },
      "mine.png",
      { bytes, format: "png", size: [1, 1] },
      { credit: "Me" },
    );
    expect(viewAt(next, { look: 0, view: 0 })?.lights).toEqual([
      { light: "keypad", outline: SQUARE },
      { light: "torch", glow: 4, outline: SQUARE },
    ]);
    expect([...next.builtin]).toEqual([]);
  });

  it("faults the fields the core's export rule faults (the cases' `export`)", () => {
    expect(SKIN_RULES.export.length).toBeGreaterThan(8);
    for (const c of SKIN_RULES.export) {
      const doc = docOf(
        pkg({ kind: "picture", id: "a", title: "A", views: [view("front", "front.webp", c.picture)] }),
        new Map(),
        new Set(c.builtin ? ["front.webp"] : []),
      );
      expect(
        exportFindings(doc).map((f) => f.field),
        c.case,
      ).toEqual(c.fields);
    }
  });

  it("takes an SVG drawing's size where the core's profile does (the cases' `svgSize`)", () => {
    expect(SKIN_RULES.svgSize.length).toBeGreaterThan(8);
    for (const c of SKIN_RULES.svgSize) {
      const read = svgSize(c.svg);
      expect("size" in read ? read.size : null, c.svg).toEqual(c.size);
    }
  });

  it("replaces a picture: its old rights, original and cutout gone, the new rights in place, no built-in's any more", () => {
    const before = view("front", "front.webp", {
      terms: "Press use only.",
      original: { file: "front-original.jpg" },
      cutout: {},
      sources: [{ url: "https://example.org/p.jpg" }],
    });
    const doc = docOf(
      pkg({ kind: "picture", id: "a", title: "A", views: [before] }),
      new Map(),
      new Set(["front.webp"]),
    );
    const bytes = new Uint8Array([1, 2, 3]);
    const next = replacePicture(
      doc,
      { look: 0, view: 0 },
      "mine.png",
      { bytes, format: "png", size: [100, 200] },
      { credit: "Me, 2026", licence: " CC0-1.0 ", sources: [{ url: "https://example.org/mine.png" }], terms: " " },
    );
    expect(viewAt(next, { look: 0, view: 0 })?.picture).toEqual({
      file: "mine.png",
      credit: "Me, 2026",
      licence: "CC0-1.0",
      sources: [{ url: "https://example.org/mine.png" }],
    });
    expect(next.pictures.get("mine.png")?.bytes).toBe(bytes);
    expect(next.builtin.has("front.webp")).toBe(false);
    expect(viewAt(next, { look: 0, view: 0 })?.frame).toEqual([0, 0, 100, 200]);
    expect(() =>
      replacePicture(doc, { look: 0, view: 3 }, "x.png", { bytes, format: "png", size: [1, 1] }, { credit: "x" }),
    ).toThrow("the look 0 has no view 3");
  });

  it("takes a drawing whose root's width and height are its viewBox's, and says why not and what to do, as the core does", () => {
    const fix = "give the drawing a width and height equal to its viewBox";
    // its width and height its viewBox's: in pixels, or as numbers alone, written any way SVG writes a number
    expect(svgSize('<svg viewBox="0 0 624 1020" width="624px" height="1020.0">')).toEqual({ size: [624, 1020] });
    expect(svgSize("<svg width='624' viewBox='0 0 624 1020' height='1020'>")).toEqual({ size: [624, 1020] });
    // none given, or another size or unit: refused in the core's words, with the fix
    expect(svgSize('<svg viewBox="0 0 624 1020" height="1020">')).toEqual({
      error: `the drawing gives its root no \`width\`: an SVG picture's width and height are its viewBox's, 624 and 1020; ${fix}`,
    });
    expect(svgSize('<svg viewBox="0 0 624 1020" width="165.1mm" height="1020">')).toEqual({
      error: `the drawing gives its root the width \`165.1mm\`: an SVG picture's width is its viewBox's, 624 (or \`624px\`); ${fix}`,
    });
    expect(svgSize('<svg viewBox="0 0 624 1020" width="624" height="100%">')).toEqual({
      error: `the drawing gives its root the height \`100%\`: an SVG picture's height is its viewBox's, 1020 (or \`1020px\`); ${fix}`,
    });
    // a stroke's width on the root is not its width
    expect(svgSize('<svg viewBox="0 0 10 20" stroke-width="10" height="20">')).toHaveProperty("error");
    // a picture the package holds is drawn at its viewBox's size, whatever its root says besides
    expect(svgViewBox('<svg viewBox="0 0 624 1020">')).toEqual({ size: [624, 1020] });
  });

  it("replaces a copied picture: the copy's name holds the new bytes, no copy of the file it copied any more", () => {
    const doc = docOf(
      pkg({ kind: "picture", id: "a", title: "A", views: [view("front", "a-front.webp", {})] }),
      new Map(),
      new Set(),
      new Map([["a-front.webp", "blue-front.webp"]]),
    );
    const bytes = new Uint8Array([1, 2, 3]);
    const next = replacePicture(
      doc,
      { look: 0, view: 0 },
      "a-front.webp",
      { bytes, format: "webp", size: [100, 200] },
      { credit: "Me, 2026" },
    );
    expect(next.pictures.get("a-front.webp")?.bytes).toBe(bytes);
    expect(next.copies.size).toBe(0);
    // the document before it as it was: Undo keeps both
    expect(doc.copies.get("a-front.webp")).toBe("blue-front.webp");
  });

  it("knows a picture's format by its name or media type, and an SVG's size by its viewBox", () => {
    expect(["a.webp", "b.PNG", "c.jpg", "d.jpeg", "e.svg", "f.tiff"].map((n) => pictureFormatOf(n))).toEqual([
      "webp",
      "png",
      "jpeg",
      "jpeg",
      "svg",
      undefined,
    ]);
    expect(pictureFormatOf("blob", "image/svg+xml")).toBe("svg");
    expect(
      svgSize(
        '<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 1000" width="600" height="1000">',
      ),
    ).toEqual({ size: [600, 1000] });
    expect(svgSize('<svg viewBox="0,0,20,30" width="20" height="30">')).toEqual({ size: [20, 30] });
    expect(svgSize("<svg>")).toEqual({
      error: 'the drawing gives no viewBox: its root needs viewBox="0 0 width height"',
    });
    expect(svgSize('<svg viewBox="10 0 20 30">')).toHaveProperty("error");
    expect(svgSize('<svg viewBox="0 0 20.5 30">')).toHaveProperty("error");
    expect(svgSize('<svg viewBox="0 0 20000 30">')).toHaveProperty("error");
    expect(svgSize("<html>")).toEqual({ error: "the file holds no <svg> element" });
  });

  it("names a new picture's file by its look and view, never one the package holds", () => {
    const doc = docOf(
      pkg({ kind: "picture", id: "grey", title: "Grey", views: [view("front", "grey-front.svg", FREE, "open")] }),
    );
    expect(newPictureFile(doc, { look: 0, view: 0 }, "webp")).toBe("grey-front-open.webp");
    const taken = docOf(
      pkg({ kind: "picture", id: "grey", title: "Grey", views: [view("front", "grey-front.svg", FREE)] }),
    );
    expect(newPictureFile(taken, { look: 0, view: 0 }, "svg")).toBe("grey-front-2.svg");
    expect(newPictureFile(taken, { look: 0, view: 0 }, "jpeg")).toBe("grey-front.jpg");
  });

  it("files a picked picture under its own name, the extension its format's, whatever the name's case", () => {
    const doc = docOf(
      pkg({ kind: "picture", id: "grey", title: "Grey", views: [view("front", "IMG_0001.jpg", FREE)] }),
    );
    expect(pictureFile(doc, "IMG_0001.JPG", "jpeg")).toBe("IMG_0001-2.jpg");
    expect(pictureFile(doc, "photo.jpeg", "jpeg")).toBe("photo.jpg");
    expect(pictureFile(doc, "blob", "png")).toBe("blob.png");
    expect(pictureFile(doc, "My photo (1).WEBP", "webp")).toBe("My-photo-1-.webp");
    expect(pictureFile(doc, "...", "svg")).toBe("picture.svg");
  });
});
