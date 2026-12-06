// SPDX-License-Identifier: MPL-2.0
// Outlines imported from an SVG drawing (`./importSvg.ts`): the core's answer as the editor's list (each row by its
// status, `left_alone` shown as "left"), counted, with the outlines the preview draws; and the core's manifest applied
// as the document, its pictures kept, a text with no manifest refused in words.

import type { SkinSvgImported } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { docOf, shapesOf, viewAt, type NewPicture } from "./document";
import { currentOutlines, importCounts, importedDoc, importedOutlines, importLines } from "./importSvg";

const VIEW = { look: 0, view: 0 };

/** An answer replacing key 1, adding screen sub, refusing key 11, and naming one shape of no known kind. */
function answer(manifest: string): SkinSvgImported {
  return {
    manifest,
    rows: [
      {
        name: "key-1",
        item: "key 1",
        outcome: "replaced",
        reason: "",
        line: 4,
        outline: "[[101,601],[181,601],[181,651]]",
      },
      { name: "screen-sub", item: "screen sub", outcome: "added", reason: "", rect: [6, 6, 20, 10] },
      { name: "decoration", item: "", outcome: "left_alone", reason: "no known kind", line: 9 },
      { name: "key-11", item: "", outcome: "refused", reason: "key-11: the TF-1 has no key 11", line: 12 },
    ],
    unknown: [{ name: "g1", element: "g", line: 2 }],
    lines: ["replaced key-1", "added screen-sub"],
  };
}

describe("outlines imported from an SVG drawing", () => {
  it("lists the core's rows by status, each outline read, then the shapes of no known kind left alone", () => {
    const lines = importLines(answer("{}"));
    expect(lines.map((l) => [l.status, l.name])).toEqual([
      ["replaced", "key-1"],
      ["added", "screen-sub"],
      ["left", "decoration"],
      ["refused", "key-11"],
      ["left", "g1"],
    ]);
    expect(lines[0]?.outline).toEqual({
      kind: "ring",
      ring: [
        [101, 601],
        [181, 601],
        [181, 651],
      ],
    });
    expect(lines[1]?.outline).toEqual({ kind: "box", box: [6, 6, 20, 10] });
    expect(lines[4]?.reason).toBe("a g of no known kind (line 2)");
    expect(importCounts(lines)).toEqual({ replaced: 1, added: 1, left: 2, refused: 1 });
    expect(importedOutlines(lines)).toHaveLength(2);
  });

  it("applies the core's manifest as the document, its pictures kept; a text of no /5 manifest refused in words", () => {
    const picture: NewPicture = { bytes: new Uint8Array([1]), format: "png", size: [1, 1] };
    const doc = docOf(testPackage(), new Map([["new.png", picture]]), new Set(["silver-front.webp"]));
    const changed = testPackage();
    if (changed.looks[0]?.kind === "picture") changed.looks[0].views[0]?.keys?.splice(1, 1);
    const next = importedDoc(doc, answer(JSON.stringify(changed)));
    if ("error" in next) throw new Error(next.error);
    expect(viewAt(next, VIEW)?.keys?.map((k) => k.key)).toEqual(["1", "3", "power"]);
    expect(next.pictures.get("new.png")).toBe(picture);
    expect([...next.builtin]).toEqual(["silver-front.webp"]);
    expect(importedDoc(doc, answer("{"))).toHaveProperty("error");
    expect(importedDoc(doc, answer('{"schema":"ngfxe.skin/4","skins":[]}'))).toEqual({
      error: "the import's manifest is not one of ngfxe.skin/5",
    });
  });

  it("gives the view's own outlines the preview draws under the imported ones, its frame apart", () => {
    const doc = docOf(testPackage());
    expect(currentOutlines(doc, VIEW)).toHaveLength(shapesOf(doc, VIEW).length - 1);
  });
});
