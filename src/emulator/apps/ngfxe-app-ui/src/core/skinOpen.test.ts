// SPDX-License-Identifier: MPL-2.0
// A package opened for the editor (its manifest's text and its pictures, beside the page or from the core) and a draft
// read back.

import { describe, expect, it, vi } from "vitest";

import { builtinPictures, draftOpenedOf, openedOf } from "./skinOpen";

const BASE = "https://app.example/app/";

describe("a skin package opened for the editor", () => {
  it("has a built-in package's pictures beside the page", async () => {
    expect(builtinPictures("rh-20", ["front.webp", "keypad-mask.png"], BASE)).toEqual({
      "front.webp": "https://app.example/app/skins/rh-20/front.webp",
      "keypad-mask.png": "https://app.example/app/skins/rh-20/keypad-mask.png",
    });
    const doc = {
      package: "rh-20",
      manifest: '{"schema":"ngfxe.skin/5"}',
      files: ["front.webp"],
      builtin: ["front.webp"],
    };
    const asked: string[] = [];
    const o = await openedOf(
      doc,
      true,
      (f) => {
        asked.push(f);
        return Promise.resolve(`blob:${f}`);
      },
      BASE,
    );
    expect(o).toEqual({
      manifest: '{"schema":"ngfxe.skin/5"}',
      pictures: { "front.webp": "https://app.example/app/skins/rh-20/front.webp" },
      builtin: ["front.webp"],
    });
    expect(asked).toEqual([]);
  });

  it("reads an installed package's pictures from the core, and is refused in its words where one is not given", async () => {
    const doc = {
      package: "mine",
      manifest: '{"schema":"ngfxe.skin/5"}',
      files: ["front.png", "back.png"],
      builtin: ["front.png"],
    };
    const o = await openedOf(doc, false, (f) => Promise.resolve(`blob:${f}`));
    expect(o.pictures).toEqual({ "front.png": "blob:front.png", "back.png": "blob:back.png" });
    // a duplicate's picture that is a built-in package's, as the core marks it
    expect(o.builtin).toEqual(["front.png"]);
    const revoked: string[] = [];
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation((u) => revoked.push(u));
    await expect(
      openedOf(doc, false, (f) =>
        f === "back.png" ? Promise.reject(new Error("back.png is not in the skin mine")) : Promise.resolve(`blob:${f}`),
      ),
    ).rejects.toThrow("back.png is not in the skin mine");
    // the picture read before the refusal let go
    expect(revoked).toEqual(["blob:front.png"]);
    revoke.mockRestore();
  });

  it("reads a draft back: its document and block as kept, its new pictures from the core", async () => {
    const doc = {
      id: "rh-20-copy",
      package: "rh-20",
      changed: 1_763_200_000_000,
      manifest: '{"id":"rh-20-copy"}',
      editor: null,
      files: ["front.png"],
    };
    const asked: string[] = [];
    const d = await draftOpenedOf(doc, (f) => {
      asked.push(f);
      return Promise.resolve(`blob:${f}`);
    });
    expect(d).toEqual({
      id: "rh-20-copy",
      package: "rh-20",
      changed: 1_763_200_000_000,
      manifest: '{"id":"rh-20-copy"}',
      editor: null,
      pictures: { "front.png": "blob:front.png" },
      copies: [],
    });
    expect(asked).toEqual(["front.png"]);
    await expect(
      draftOpenedOf(doc, () => Promise.reject(new Error("front.png is not a picture of the skin draft rh-20-copy"))),
    ).rejects.toThrow("front.png is not a picture of the skin draft rh-20-copy");
  });
});
