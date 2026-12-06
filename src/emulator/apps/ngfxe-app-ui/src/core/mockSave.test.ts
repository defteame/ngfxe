// SPDX-License-Identifier: MPL-2.0
// A skin saved with the files it brings, through the demo core: a new picture and a copy saved and reopened as the core
// keeps them, the core's refusals in its words, and a draft keeping its new pictures and copies.

import { describe, expect, it } from "vitest";

import type { Skin5Package, SkinPackage } from "@ngfxe/core";

import { DEMO_SKIN, createMockCore } from "./mock";
import { namedFiles, savedPictures } from "./mockSave";

/** The demo's package of the person's own (`skins: "draft"`), as its library lists it. */
const MINE: SkinPackage = { ...DEMO_SKIN, id: "demo-phone-copy", title: "Demo Phone copy", built_in: false };

/** A PNG's first bytes: a picture the editor brings. */
const PNG = new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])]);

/** `pkg` with its first look's views' pictures renamed by `files` (in the views' order; undefined keeps a name). */
function renamed(pkg: Skin5Package, files: (string | undefined)[]): Skin5Package {
  const next = structuredClone(pkg);
  const look = next.looks[0];
  if (look?.kind !== "picture") throw new Error("a picture look");
  look.views.forEach((v, i) => {
    const f = files[i];
    if (f !== undefined) v.picture.file = f;
  });
  return next;
}

describe("a save that brings files, through the demo core", () => {
  it("saves a new picture and a copy, and reopens with them, the files no longer named gone", async () => {
    const core = createMockCore({ skins: "draft" });
    const opened = await core.skinOpen(MINE);
    const pkg = JSON.parse(opened.manifest) as Skin5Package;
    const [front, back] = namedFiles(pkg);
    if (front === undefined || back === undefined) throw new Error("two views");
    const edited = renamed(pkg, ["front-2.png", "back-2.svg"]);
    const saved = await core.skinSave(MINE.id, JSON.stringify(edited), {
      files: [{ name: "front-2.png", file: PNG }],
      copies: [{ name: "back-2.svg", from: back }],
    });
    expect(saved.version).toBe(pkg.version + 1);
    const again = await core.skinOpen(MINE);
    const kept = JSON.parse(again.manifest) as Skin5Package;
    expect(kept.version).toBe(pkg.version + 1);
    expect(namedFiles(kept).slice(0, 2)).toEqual(["front-2.png", "back-2.svg"]);
    expect(again.pictures["front-2.png"]).toBe("data:image/png;base64,iVBORw0KGgo=");
    expect(again.pictures["back-2.svg"]).toBe(opened.pictures[back]);
    expect(again.pictures[front]).toBeUndefined();
    expect(again.pictures[back]).toBeUndefined();
    expect(await core.skinPictureUrl(MINE, "front-2.png")).toBe("data:image/png;base64,iVBORw0KGgo=");
    // saved again without files: the pictures as they were kept
    const twice = await core.skinSave(MINE.id, JSON.stringify({ ...kept }));
    expect(twice.version).toBe(pkg.version + 2);
    expect((await core.skinOpen(MINE)).pictures["front-2.png"]).toBe("data:image/png;base64,iVBORw0KGgo=");
  });

  it("refuses in the core's words, nothing kept", async () => {
    const core = createMockCore({ skins: "draft" });
    const opened = await core.skinOpen(MINE);
    const pkg = JSON.parse(opened.manifest) as Skin5Package;
    const [front, back] = namedFiles(pkg);
    if (front === undefined || back === undefined) throw new Error("two views");
    const missing = JSON.stringify(renamed(pkg, ["nowhere.png"]));
    await expect(core.skinSave(MINE.id, missing)).rejects.toThrow(
      "`nowhere.png` is not in the package `demo-phone-copy`",
    );
    await expect(
      core.skinSave(MINE.id, JSON.stringify(pkg), { files: [{ name: "stray.png", file: PNG }] }),
    ).rejects.toThrow("`stray.png` is brought, but the manifest names no file `stray.png`");
    // nothing kept: the package opens as it did, its version too
    expect(await core.skinOpen(MINE)).toEqual(opened);
    // a copy onto a name the package has: that file replaced by the copy's bytes
    const over = await savedPictures("p", pkg, opened.pictures, { copies: [{ name: front, from: back }] });
    expect(typeof over === "string" ? over : over[front]).toBe(opened.pictures[back]);
    // the rule itself: a name brought twice, a copy of a file there is not
    const twice = await savedPictures("p", pkg, opened.pictures, {
      files: [{ name: front, file: PNG }],
      copies: [{ name: front, from: back }],
    });
    expect(twice).toBe(`\`${front}\` is brought twice: a file of a package has one name, and a name one file`);
    const none = await savedPictures("p", renamed(pkg, ["x.png"]), opened.pictures, {
      copies: [{ name: "x.png", from: "gone.png" }],
    });
    expect(none).toBe("`x.png` is a copy of `gone.png`, which neither `p` nor the save holds");
  });

  it("keeps a draft's new pictures and copies, and reads them back", async () => {
    const core = createMockCore({ skins: "draft" });
    const opened = await core.skinOpen(MINE);
    await core.skinKeepDraft(MINE.id, {
      package: MINE.id,
      manifest: opened.manifest,
      files: [{ name: "front-2.png", file: PNG }],
      copies: [{ name: "back-2.svg", from: "back.svg" }],
    });
    const read = await core.skinReadDraft(MINE.id);
    expect(read.pictures).toEqual({ "front-2.png": "data:image/png;base64,iVBORw0KGgo=" });
    expect(read.copies).toEqual([{ name: "back-2.svg", from: "back.svg" }]);
  });
});
