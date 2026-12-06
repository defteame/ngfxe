// SPDX-License-Identifier: MPL-2.0
// The editing session: where it opens, what showing another look or view does, steps undone and redone, a check's
// finding shown, saves and copies, drafts resumed and discarded, and a manifest's text read into the format's types or
// refused in words (a package made for an older ngfxe named as such).

import { afterEach, describe, expect, it, vi } from "vitest";

import type { Skin5Package, Skin5View, SkinPackage } from "@ngfxe/core";

import { setField } from "../../model/skin-edit/document";
import { readManifest } from "./open";
import { manifestText, saveWhy, unsaved } from "./save";
import { createSession, docNow, holdPictures, openingAt, shownView } from "./session";

const view = (side: Skin5View["side"], pose?: string): Skin5View => ({
  side,
  ...(pose === undefined ? {} : { pose, scale: 9.5 }),
  picture: { file: `${pose === undefined ? "" : `${pose}-`}${side}.webp`, credit: "A. Person, 2026" },
  frame: [0, 0, 10, 10],
  keys: [
    {
      key: "5",
      outline: [
        [1, 1],
        [3, 1],
        [3, 3],
        [1, 3],
      ],
    },
  ],
});

const DOC: Skin5Package = {
  schema: "ngfxe.skin/5",
  id: "p",
  version: 1,
  title: "P",
  author: "a",
  fits: ["AB-12"],
  looks: [
    { id: "palette", kind: "generic", title: "Palette", colours: {} },
    { id: "grey", kind: "picture", title: "Grey", views: [view("back"), view("front"), view("left")] },
    { id: "blue", kind: "picture", title: "Blue", views: [view("back", "closed"), view("front", "closed")] },
  ],
};

const PKG: SkinPackage = {
  id: "p",
  title: "P",
  built_in: true,
  skins: [],
  fits: ["AB-12"],
  findings: [],
  files: ["front.webp", "back.webp"],
  front: null,
};

const KEY = { look: 1, view: 1, kind: "key", index: 0 } as const;

describe("the editing session", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("lets its pictures' object URLs go a task after no editor shows it, and keeps them where one shows it again", () => {
    vi.useFakeTimers();
    const revoked: string[] = [];
    vi.spyOn(URL, "revokeObjectURL").mockImplementation((u) => revoked.push(u));
    const s = createSession(PKG, DOC, { "front.webp": "blob:front", "back.webp": "skins/demo/back.webp" });
    // shown again at once (React mounting the editor twice): kept
    holdPictures(s)();
    const release = holdPictures(s);
    vi.runAllTimers();
    expect(revoked).toEqual([]);
    release();
    vi.runAllTimers();
    expect(revoked).toEqual(["blob:front"]);
  });

  it("opens at the first look of pictures, at its front, or where its door says", () => {
    expect(openingAt(DOC)).toEqual({ look: 1, view: 1 });
    expect(openingAt(DOC, { look: "blue" })).toEqual({ look: 2, view: 1 });
    expect(openingAt(DOC, { look: "blue", view: "back@closed" })).toEqual({ look: 2, view: 0 });
    expect(openingAt(DOC, { look: "none", view: "left" })).toEqual({ look: 1, view: 2 });
  });

  it("shows another view or look fitted the first time, as it was left after, nothing selected; a hidden layer's selection goes", () => {
    const s = createSession(PKG, DOC, {});
    expect(shownView(s.getState())?.side).toBe("front");
    s.getState().setCanvas({ fit: false, zoom: 4, centre: [1, 2] });
    s.getState().select({ shapes: [KEY], nodes: [] });
    s.getState().showView(2);
    expect(s.getState()).toMatchObject({ view: { look: 1, view: 2 }, canvas: null, selection: { shapes: [] } });
    // each view keeps its own zoom: the front's back as it was left
    s.getState().setCanvas({ fit: false, zoom: 2, centre: [5, 5] });
    s.getState().showView(1);
    expect(s.getState().canvas).toEqual({ fit: false, zoom: 4, centre: [1, 2] });
    s.getState().showView(2);
    expect(s.getState().canvas).toEqual({ fit: false, zoom: 2, centre: [5, 5] });
    s.getState().showLook(2);
    expect(s.getState().view).toEqual({ look: 2, view: 1 });
    s.getState().select({ shapes: [{ ...KEY, look: 2 }], nodes: [] });
    s.getState().showLayer("screens", false);
    expect(s.getState().selection.shapes).toHaveLength(1);
    s.getState().showLayer("keys", false);
    expect(s.getState().selection.shapes).toEqual([]);
    expect(s.getState().layers).toMatchObject({ keys: false, screens: false, frame: true });
  });

  it("keeps each change a step, a field typed into one until it is left, undone and redone", () => {
    let t = 0;
    const s = createSession(PKG, DOC, {}, {}, () => (t += 1000));
    const title = (text: string) => {
      s.getState().change(setField(docNow(s.getState()), ["title"], text), { label: "title", group: "title" });
    };
    title("Pa");
    title("Pal");
    s.getState().endGesture();
    title("Pale");
    expect(docNow(s.getState()).manifest.title).toBe("Pale");
    s.getState().undo();
    expect(docNow(s.getState()).manifest.title).toBe("Pal");
    s.getState().undo();
    expect(docNow(s.getState()).manifest.title).toBe("P");
    s.getState().undo();
    expect(docNow(s.getState()).manifest.title).toBe("P");
    s.getState().redo();
    s.getState().redo();
    expect(docNow(s.getState()).manifest.title).toBe("Pale");
  });

  it("undo gives back the selection and the view its step was made in; redo where it was left", () => {
    const s = createSession(PKG, DOC, {});
    s.getState().select({ shapes: [KEY], nodes: [] });
    s.getState().setCanvas({ fit: false, zoom: 3, centre: [4, 4] });
    s.getState().change(setField(docNow(s.getState()), ["title"], "Pale"), { label: "title" });
    // elsewhere since: another view, nothing selected
    s.getState().showView(2);
    s.getState().undo();
    expect(docNow(s.getState()).manifest.title).toBe("P");
    expect(s.getState()).toMatchObject({
      view: { look: 1, view: 1 },
      selection: { shapes: [KEY], nodes: [] },
      canvas: { fit: false, zoom: 3, centre: [4, 4] },
    });
    s.getState().select({ shapes: [], nodes: [] });
    s.getState().redo();
    expect(s.getState()).toMatchObject({ view: { look: 1, view: 2 }, selection: { shapes: [], nodes: [] } });
  });

  it("gives a gesture up: its open step dropped, nothing left to undo", () => {
    const s = createSession(PKG, DOC, {});
    s.getState().change(setField(docNow(s.getState()), ["title"], "Pa"), { label: "drag", group: "drag" });
    s.getState().discard();
    expect(docNow(s.getState()).manifest.title).toBe("P");
    expect(s.getState().history.steps).toHaveLength(1);
  });

  it("shows what a finding points at: its view, its shape selected on a layer shown; a package's, nothing", () => {
    const s = createSession(PKG, DOC, {});
    s.getState().showLayer("keys", false);
    // the key of the second look's front: its view shown, the key selected, the keys' layer on again
    s.getState().reveal({ words: "w", error: true, skin: 2, view: 1, shape: { kind: "key", index: 0 } });
    expect(s.getState().view).toEqual({ look: 2, view: 1 });
    expect(s.getState().selection).toEqual({ shapes: [{ look: 2, view: 1, kind: "key", index: 0 }], nodes: [] });
    expect(s.getState().layers.keys).toBe(true);
    // a view's field: the view, nothing selected; a shape no longer there: nothing selected either
    s.getState().reveal({ words: "w", error: false, skin: 1, view: 2, field: "original" });
    expect([s.getState().view, s.getState().selection.shapes]).toEqual([{ look: 1, view: 2 }, []]);
    s.getState().reveal({ words: "w", error: true, skin: 1, view: 0, shape: { kind: "key", index: 7 } });
    expect([s.getState().view, s.getState().selection.shapes]).toEqual([{ look: 1, view: 0 }, []]);
    // the package's own: the view stays, nothing selected (the package's details)
    s.getState().select({ shapes: [{ look: 1, view: 0, kind: "key", index: 0 }], nodes: [] });
    s.getState().reveal({ words: "w", error: true, field: "title" });
    expect([s.getState().view, s.getState().selection.shapes]).toEqual([{ look: 1, view: 0 }, []]);
  });

  it("holds a built-in package's pictures as the publisher's", () => {
    expect([...docNow(createSession(PKG, DOC, {}).getState()).builtin]).toEqual(["front.webp", "back.webp"]);
    const mine = createSession({ ...PKG, built_in: false }, DOC, {});
    expect(docNow(mine.getState()).builtin.size).toBe(0);
  });

  it("holds the pictures the core marks a built-in package's as the publisher's: a duplicate's too", () => {
    // a person's own package whose front picture is a built-in package's, by its bytes (the core's word on opening)
    const dup = createSession({ ...PKG, built_in: false }, DOC, {}, {}, Date.now, ["front.webp"]);
    expect([...docNow(dup.getState()).builtin]).toEqual(["front.webp"]);
    // a built-in package's, as the core marks them
    const own = createSession(PKG, DOC, {}, {}, Date.now, ["back.webp"]);
    expect([...docNow(own.getState()).builtin]).toEqual(["back.webp"]);
  });

  it("keeps a save with the history: the document saved, an undo past it changed again, a redo back saved", () => {
    const s = createSession({ ...PKG, built_in: false }, DOC, {});
    expect([unsaved(s.getState()), s.getState().saved.version]).toEqual([false, 1]);
    s.getState().change(setField(docNow(s.getState()), ["title"], "Pale"), { label: "title" });
    expect(unsaved(s.getState())).toBe(true);
    expect(saveWhy(s.getState()).on).toBe(true);
    // what a save sends: the document at the version the core last saved
    expect(JSON.parse(manifestText(docNow(s.getState()), 1))).toMatchObject({ id: "p", title: "Pale", version: 1 });
    s.getState().saving();
    expect(saveWhy(s.getState())).toMatchObject({ on: false, why: "Saving…" });
    s.getState().savedAs(docNow(s.getState()), 2);
    expect([unsaved(s.getState()), s.getState().saved.version, s.getState().save]).toEqual([
      false,
      2,
      { kind: "saved", version: 2, copy: false },
    ]);
    // the history kept: undone, changed from the saved; redone, saved again
    s.getState().undo();
    expect(unsaved(s.getState())).toBe(true);
    s.getState().redo();
    expect(unsaved(s.getState())).toBe(false);
    // the next save sends the version saved
    s.getState().change(setField(docNow(s.getState()), ["title"], "Paler"), { label: "title" });
    expect(JSON.parse(manifestText(docNow(s.getState()), s.getState().saved.version))).toMatchObject({ version: 2 });
    s.getState().refused("words");
    expect(s.getState().save).toEqual({ kind: "refused", words: "words" });
  });

  it("resumes a draft as a step over the package as saved, kept already, and discards every change as one step", () => {
    const mine: SkinPackage = { ...PKG, id: "p", built_in: false };
    const s = createSession(mine, DOC, {}, {}, Date.now, [], { id: "p", resumed: { ...DOC, title: "Drafted" } });
    expect(docNow(s.getState()).manifest.title).toBe("Drafted");
    expect([unsaved(s.getState()), s.getState().kept === docNow(s.getState())]).toEqual([true, true]);
    s.getState().undo();
    expect([docNow(s.getState()).manifest.title, unsaved(s.getState())]).toEqual(["P", false]);
    s.getState().redo();
    // Discard changes: the package as saved, one step that Undo takes back
    s.getState().discardChanges();
    expect([docNow(s.getState()).manifest.title, unsaved(s.getState())]).toEqual(["P", false]);
    s.getState().undo();
    expect(docNow(s.getState()).manifest.title).toBe("Drafted");
    // a save takes the draft with it
    s.getState().savedAs(docNow(s.getState()), 2);
    expect(s.getState().kept).toBeNull();
  });

  it("goes on with a copy saved as a session of its own, a built-in package never saved in place", () => {
    const s = createSession(PKG, DOC, {});
    // a built-in package's Save is Save a copy…: on, changed or not; its draft kept under its copy's id
    expect(saveWhy(s.getState()).on).toBe(true);
    expect(s.getState().draft).toBe(`${PKG.id}-copy`);
    s.getState().change(setField(docNow(s.getState()), ["title"], "Pale"), { label: "title" });
    expect(saveWhy(s.getState()).on).toBe(true);
    const text = manifestText(docNow(s.getState()), 1, { id: "mine", title: "Mine" });
    expect(JSON.parse(text)).toMatchObject({ id: "mine", title: "Mine", version: 1 });
    const doc = docNow(s.getState());
    s.getState().copied(
      { ...PKG, id: "mine", title: "Mine", built_in: false },
      { ...doc, manifest: { ...doc.manifest, id: "mine", title: "Mine", version: 1 } },
    );
    expect(s.getState().pkg).toMatchObject({ id: "mine", built_in: false });
    expect(s.getState().draft).toBe("mine");
    expect(docNow(s.getState()).manifest).toMatchObject({ id: "mine", title: "Mine" });
    expect([unsaved(s.getState()), s.getState().save]).toEqual([false, { kind: "saved", version: 1, copy: true }]);
    // its pictures still the publisher's: their provenance travels with the copy
    expect([...docNow(s.getState()).builtin]).toEqual(["front.webp", "back.webp"]);
    // a history of its own: nothing to undo
    s.getState().undo();
    expect(docNow(s.getState()).manifest.id).toBe("mine");
  });

  it("reads a manifest's text into the format's types, and refuses one that is none in words", () => {
    expect(readManifest(JSON.stringify(DOC))).toEqual({ doc: DOC });
    const bad = readManifest("{");
    expect("error" in bad ? bad.error : "").toMatch(/^skin\.json is not JSON: /);
    expect(readManifest(JSON.stringify({ schema: "ngfxe.skin/4", skins: [] }))).toEqual({
      error: "Made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only.",
    });
    expect(readManifest(JSON.stringify({ ...DOC, schema: "ngfxe.skin/6" }))).toEqual({
      error: "skin.json is not an ngfxe.skin/5 manifest.",
    });
    expect(readManifest("[]")).toHaveProperty("error");
  });
});
