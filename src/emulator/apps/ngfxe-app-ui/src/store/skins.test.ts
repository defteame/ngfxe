// SPDX-License-Identifier: MPL-2.0
// The skins as the store keeps them, over the demo core: listed, duplicated (a person's own id asks to be replaced),
// renamed, deleted; a running phone's picker; the editor's door.

import { describe, expect, it } from "vitest";

import { offeredSkins } from "../model/skin/views";
import { running, started, until } from "../test/harness";

describe("the skin library", () => {
  it("is listed when its page opens: the built-in package, none of mine yet", async () => {
    const h = await started();
    h.store.getState().openSkins();
    expect(h.store.getState().route).toBe("skins");
    await until(() => h.store.getState().skins !== null);
    const l = h.store.getState().skins;
    expect(l?.packages.map((p) => [p.id, p.built_in])).toEqual([["demo-phone", true]]);
    expect(l?.drafts).toEqual([]);
  });

  it("saves a duplicate as one of mine, asks to replace one of my ids, and replaces it when told", async () => {
    const h = await started();
    h.store.getState().openSkins();
    await until(() => h.store.getState().skins !== null);
    const demo = h.store.getState().skins?.packages[0];
    if (!demo) throw new Error("no built-in package");
    const s = () => h.store.getState();
    expect(await s().duplicateSkin(demo, "mine", "Mine")).toBe(true);
    await until(() => s().skins?.packages.some((p) => p.id === "mine") === true);
    expect(await s().duplicateSkin(demo, "mine", "Again")).toBe(false);
    expect(s().skinRefusal).toMatchObject({ id: "mine", mine: true });
    expect(await s().duplicateSkin(demo, "mine", "Again", true)).toBe(true);
    expect(s().skinRefusal).toBeNull();
    await until(() => s().skins?.packages.find((p) => p.id === "mine")?.title === "Again");
    // a built-in package's id is refused in words, never asked to replace
    expect(await s().duplicateSkin(demo, "demo-phone", "No")).toBe(false);
    expect(s().skinRefusal).toMatchObject({ id: "demo-phone", mine: false });
  });

  it("renames one of mine and deletes it", async () => {
    const h = await started();
    const s = () => h.store.getState();
    s().openSkins();
    await until(() => s().skins !== null);
    const demo = s().skins?.packages[0];
    if (!demo) throw new Error("no built-in package");
    await s().duplicateSkin(demo, "mine", "Mine");
    expect(await s().renameSkin("mine", "Silver")).toBe(true);
    await until(() => s().skins?.packages.find((p) => p.id === "mine")?.title === "Silver");
    s().deleteSkin("mine");
    await until(() => s().skins?.packages.every((p) => p.id !== "mine") === true);
  });

  it("is what a running phone's picker offers: a package duplicated in the library is offered at once", async () => {
    const h = await started();
    const s = () => h.store.getState();
    await s().powerOn();
    await running(h);
    s().refreshSkins();
    await until(() => s().skins !== null);
    const demo = s().skins?.packages[0];
    if (!demo) throw new Error("no built-in package");
    const offered = () => {
      const face = s().phone?.face;
      return face ? offeredSkins(face).map((k) => k.skin?.package ?? "") : [];
    };
    expect(offered()).not.toContain("mine");
    await s().duplicateSkin(demo, "mine", "Mine");
    await until(() => offered().includes("mine"));
  });

  it("opens the editor's door from the library and closes it back to the library", async () => {
    const h = await started();
    const s = () => h.store.getState();
    s().openSkins();
    s().editSkin("mine", "library");
    expect(s().editing).toEqual({ package: "mine", door: "library" });
    expect(s().route).toBe("skin-editor");
    s().closeSkinEditor();
    expect(s().editing).toBeNull();
    expect(s().route).toBe("skins");
  });

  it("saves one of mine a version up through the core, refusing in its words a built-in one and a version saved since", async () => {
    const h = await started();
    h.store.getState().openSkins();
    await until(() => h.store.getState().skins !== null);
    const demo = h.store.getState().skins?.packages[0];
    if (!demo) throw new Error("no built-in package");
    expect(await h.store.getState().duplicateSkin(demo, "mine", "Mine")).toBe(true);
    const at = (version: number) => JSON.stringify({ schema: "ngfxe.skin/5", id: "mine", version });
    expect(await h.core.skinSave("mine", at(1))).toMatchObject({ package: "mine", error: null, version: 2 });
    await expect(h.core.skinSave("mine", at(1))).rejects.toThrow(
      "`mine` was saved as version 2 since this one, version 1, was opened: open it again",
    );
    expect(await h.core.skinSave("mine", at(2))).toMatchObject({ version: 3 });
    await expect(h.core.skinSave("demo-phone", at(1))).rejects.toThrow(
      "`demo-phone` is a built-in skin: it is saved as a copy, under an id of your own",
    );
    await expect(h.core.skinSave("not-mine", at(1))).rejects.toThrow("no skin `not-mine` is built in or imported");
  });

  it("saves a package as a copy through the core under the manifest's id, refusing in its words an id taken, built in or its own", async () => {
    const h = await started();
    h.store.getState().openSkins();
    await until(() => h.store.getState().skins !== null);
    const demo = h.store.getState().skins?.packages[0];
    if (!demo) throw new Error("no built-in package");
    const copy = (id: string) => JSON.stringify({ schema: "ngfxe.skin/5", id, title: "Mine", version: 1 });
    expect(await h.core.skinSaveCopy(demo, copy("mine"))).toMatchObject({ package: "mine", error: null, version: 1 });
    await until(() => h.store.getState().skins?.packages.some((p) => p.id === "mine" && p.title === "Mine") === true);
    await expect(h.core.skinSaveCopy(demo, copy("mine"))).rejects.toThrow("`mine` is one of your skins already");
    expect(await h.core.skinSaveCopy(demo, copy("mine"), true)).toMatchObject({ package: "mine" });
    // the id it is copied from, and a built-in package's id from a package of the person's
    await expect(h.core.skinSaveCopy(demo, copy("demo-phone"))).rejects.toThrow("a copy needs an id of its own");
    const mine = h.store.getState().skins?.packages.find((p) => p.id === "mine");
    if (!mine) throw new Error("the copy is not listed");
    await expect(h.core.skinSaveCopy(mine, copy("demo-phone"))).rejects.toThrow("is a built-in skin's id");
    // a copy saved goes on a version up in place
    expect(await h.core.skinSave("mine", copy("mine"))).toMatchObject({ version: 2 });
  });
});
