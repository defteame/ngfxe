// SPDX-License-Identifier: MPL-2.0
// The structure operations (`./structureOps.ts`) over a package of one pose (a 5140-like body in Blue) and the tests'
// package (Silver, several poses, a generic look). Each operation is one step; each refusal is in words, never a throw;
// what an operation leaves unchanged is shared with the document before it (Undo keeps both); and each result is
// written back byte for byte by the canonical writer and holds the format's rules.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5PictureLook } from "@ngfxe/core";

import { testPackage } from "../../test/skinDoc";
import { canonicalText } from "./canonical";
import { docOf, viewAt, type NewPicture, type SkinDoc } from "./document";
import {
  addGenericLook,
  addLookLike,
  addPictureLook,
  addView,
  changeLookKind,
  deleteLook,
  deleteView,
  duplicateView,
  freeSlotsOf,
  isRefused,
  moveLook,
  removeCapHole,
  renameLook,
  renameShape,
  setCapKeys,
  setLookColour,
  setLookId,
  setLookSwatch,
  setLookWears,
  setViewSlot,
  turnScreen,
  viewLoss,
  type OpResult,
  type PictureIn,
} from "./structureOps";

/** A package of one pose: Blue, its front with two keys and a screen. */
function bluePackage(): Skin5Package {
  return {
    schema: "ngfxe.skin/5",
    id: "nokia-5140",
    title: "Nokia 5140",
    version: 4,
    author: "the tests",
    fits: ["NPL-5"],
    looks: [
      {
        kind: "picture",
        id: "blue",
        title: "Blue",
        swatch: "#2a4d8f",
        views: [
          {
            side: "front",
            picture: { file: "blue-front.webp", credit: "the tests, 2026", licence: "CC0-1.0" },
            frame: [10, 20, 400, 800],
            screens: [{ display: "main", rect: [100, 100, 200, 160] }],
            keys: [
              {
                key: "lsk",
                outline: [
                  [100, 400, 8],
                  [180, 400, 8],
                  [180, 440, 8],
                  [100, 440, 8],
                ],
              },
              {
                key: "4",
                outline: [
                  [100, 500],
                  [180, 500],
                  [180, 540],
                  [100, 540],
                ],
              },
            ],
          },
        ],
      },
    ],
  };
}
const blue = (): SkinDoc => docOf(bluePackage());
const fold = (): SkinDoc => docOf(testPackage());

/** A picture of `w` × `h` pixels, filed as `file`, credited and licensed. */
function picture(file: string, w: number, h: number): PictureIn {
  const p: NewPicture = { bytes: new Uint8Array([1, 2, 3]), format: "webp", size: [w, h] };
  return {
    file,
    picture: p,
    credit: "the tests, 2026",
    licence: "CC-BY-4.0",
    sources: [{ url: "https://example.org/grey" }],
  };
}

type Done = Exclude<OpResult, { readonly refused: string }>;

/** The outcome done, else the test fails with the refusal's words. */
function done(o: OpResult): Done {
  if (isRefused(o)) throw new Error(`refused: ${o.refused}`);
  return o;
}

/** The outcome's refusal. */
function refused(o: OpResult): string {
  if (!isRefused(o)) throw new Error(`done: ${o.step}`);
  return o.refused;
}

/** The format's rules the structure keeps, each broken one in words (none: an empty list). */
function problems(m: Skin5Package): string[] {
  const out: string[] = [];
  if (m.looks.length < 1 || m.looks.length > 16) out.push(`${String(m.looks.length)} looks`);
  const ids = m.looks.map((l) => l.id);
  if (new Set(ids).size !== ids.length) out.push("ids repeat");
  const posed = m.looks.some((l) => l.kind === "picture" && l.views.some((v) => v.pose !== undefined));
  for (const l of m.looks) {
    if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(l.id) || l.id.length > 32 || l.id === "generic") out.push(`id ${l.id}`);
    if (l.title.trim() === "" || l.title.length > 40) out.push(`title ${l.title}`);
    if (l.kind !== "picture") continue;
    if (l.views.length < 1 || l.views.length > 32) out.push(`${l.id}: ${String(l.views.length)} views`);
    if (!l.views.some((v) => v.side === "front")) out.push(`${l.id}: no front`);
    const slots = l.views.map((v) => `${v.side}@${JSON.stringify(v.pose ?? null)}`);
    if (new Set(slots).size !== slots.length) out.push(`${l.id}: a side and pose twice`);
    for (const v of l.views) {
      if (posed && (v.pose === undefined || v.scale === undefined)) out.push(`${l.id}/${v.side}: no pose or scale`);
      if (!posed && v.pose !== undefined) out.push(`${l.id}/${v.side}: a pose on a phone of one`);
      const names = (v.keys ?? []).map((k) => k.key);
      if (new Set(names).size !== names.length) out.push(`${l.id}/${v.side}: a key twice`);
      const shown = typeof v.pose === "string" ? [v.pose] : (v.pose ?? []);
      for (const mv of v.moves ?? []) if (shown.includes(mv.to)) out.push(`${l.id}/${v.side}: a move to its own pose`);
    }
  }
  if (m.fits.includes("*") && (!m.looks.every((l) => l.kind === "generic") || m.fits.length !== 1)) {
    out.push("fits * with a picture look");
  }
  return out;
}

/** The document holds the format's rules, and its manifest is written back byte for byte by the canonical writer. */
function holds(doc: SkinDoc): void {
  expect(problems(doc.manifest)).toEqual([]);
  const text = canonicalText(doc.manifest);
  expect(canonicalText(JSON.parse(text))).toBe(text);
}

/** The picture look `look` of the document. */
function pictureLook(doc: SkinDoc, look: number): Skin5PictureLook {
  const l = doc.manifest.looks[look];
  if (l?.kind !== "picture") throw new Error(`look ${String(look)} is no picture look`);
  return l;
}

describe("a look added", () => {
  it("from a picture: its front the whole picture, its id from its title, its picture in the package", () => {
    const before = blue();
    const r = done(addPictureLook(before, { title: "Grey", front: picture("grey-front.webp", 624, 1020) }));
    const grey = pictureLook(r.doc, 1);
    expect(grey).toMatchObject({ kind: "picture", id: "grey", title: "Grey" });
    const front = grey.views[0];
    expect(front).toMatchObject({ side: "front", frame: [0, 0, 624, 1020] });
    expect(front?.picture).toEqual({
      file: "grey-front.webp",
      credit: "the tests, 2026",
      licence: "CC-BY-4.0",
      sources: [{ url: "https://example.org/grey" }],
    });
    expect(r.doc.pictures.get("grey-front.webp")?.size).toEqual([624, 1020]);
    expect(r.step).toBe("add the look Grey");
    expect(r.said).toBe("Look Grey added, a picture look with its front.");
    expect(r.show).toEqual({ look: 1, view: 0 });
    expect(r.node).toEqual({ kind: "look", look: 1 });
    // Blue as it was, the same object: Undo keeps both
    expect(r.doc.manifest.looks[0]).toBe(before.manifest.looks[0]);
    holds(r.doc);
  });

  it("its picture filed under a free name its format takes", () => {
    const r = done(addPictureLook(blue(), { title: "Grey", front: picture("blue-front.webp", 400, 840) }));
    expect(pictureLook(r.doc, 1).views[0]?.picture.file).toBe("blue-front-2.webp");
    expect([...r.doc.pictures.keys()]).toEqual(["blue-front-2.webp"]);
    const named = done(addPictureLook(blue(), { title: "Grey", front: picture("IMG 0001.JPG", 400, 840) }));
    expect(pictureLook(named.doc, 1).views[0]?.picture.file).toBe("IMG-0001.webp");
    expect(refused(addPictureLook(blue(), { title: "Grey", front: { ...picture("g.webp", 1, 1), credit: " " } }))).toBe(
      "Every picture needs a credit: whose it is.",
    );
  });

  it("from a picture, its outlines copied from another view by the two frames, said so", () => {
    const r = done(
      addPictureLook(blue(), {
        title: "Grey",
        front: picture("grey-front.webp", 840, 1640),
        copy: { from: { look: 0, view: 0 }, lists: ["screen", "key", "cap", "light", "move"], mode: "replace" },
      }),
    );
    expect(pictureLook(r.doc, 1).views[0]?.keys?.map((k) => k.key)).toEqual(["lsk", "4"]);
    expect(r.said).toBe(
      "Look Grey added, a picture look with its front. Its outlines were copied from Blue's front: check them on the new picture.",
    );
    holds(r.doc);
  });

  it("from a picture on a phone of several poses: its pose and scale asked, the id made unique", () => {
    const poses = ["closed", "open"];
    expect(
      refused(addPictureLook(fold(), { title: "Grey", front: picture("grey-front.webp", 600, 1000), poses })),
    ).toBe("On a phone with several poses every view needs a pose and a scale.");
    const r = done(
      addPictureLook(fold(), {
        title: "Silver",
        front: picture("silver-2-front.webp", 600, 1000),
        pose: "open",
        scale: 9.5,
        poses,
      }),
    );
    expect(pictureLook(r.doc, 2)).toMatchObject({ id: "silver-2", title: "Silver" });
    expect(pictureLook(r.doc, 2).views[0]).toMatchObject({ side: "front", pose: "open", scale: 9.5 });
    holds(r.doc);
  });

  it("from a picture to a package of generic looks alone: the phones it fits asked", () => {
    const generic = docOf({
      ...bluePackage(),
      fits: ["*"],
      looks: [{ kind: "generic", id: "plain", title: "Plain", colours: {} }],
    });
    expect(refused(addPictureLook(generic, { title: "Grey", front: picture("g.webp", 10, 20) }))).toBe(
      "A skin with a picture look needs the phones it fits: add them first.",
    );
    const r = done(addPictureLook(generic, { title: "Grey", front: picture("g.webp", 10, 20), fits: ["NPL-5"] }));
    expect(r.doc.manifest.fits).toEqual(["NPL-5"]);
    holds(r.doc);
  });

  it("like another look: its views, outlines and marks with their pictures, after it, its title and id a copy's", () => {
    const r = done(addLookLike(blue(), 0));
    const copy = pictureLook(r.doc, 1);
    expect(copy).toMatchObject({ id: "blue-copy", title: "Blue copy", swatch: "#2a4d8f" });
    // each view its own picture, a copy of Blue's under the copy's name; its outlines as they were
    const [front] = copy.views;
    expect(front?.picture).toEqual({ ...pictureLook(blue(), 0).views[0]?.picture, file: "blue-copy-front.webp" });
    expect(front?.keys).toEqual(pictureLook(blue(), 0).views[0]?.keys);
    expect([...r.doc.copies]).toEqual([["blue-copy-front.webp", "blue-front.webp"]]);
    expect(r.step).toBe("add the look Blue copy, like Blue");
    expect(r.said).toBe("Look Blue copy added (like Blue); replace its copied pictures from each view.");
    expect(r.show).toEqual({ look: 1, view: 0 });
    expect(r.node).toEqual({ kind: "look", look: 1 });
    holds(r.doc);
    const again = done(addLookLike(r.doc, 0));
    expect(again.doc.manifest.looks.map((l) => [l.id, l.title])).toEqual([
      ["blue", "Blue"],
      ["blue-copy-2", "Blue copy 2"],
      ["blue-copy", "Blue copy"],
    ]);
    // a key set by hand stays so in the copy, the others not
    const pinned = blue();
    const keys = pictureLook(pinned, 0).views[0]?.keys;
    if (keys?.[0] !== undefined) keys[0].pinned = true;
    expect(pictureLook(done(addLookLike(pinned, 0)).doc, 1).views[0]?.keys?.map((k) => k.pinned)).toEqual([
      true,
      undefined,
    ]);
  });

  it("like a look whose picture is new: the copy a new picture too; a copy taken out goes with its look", () => {
    const grey = done(addPictureLook(blue(), { title: "Grey", front: picture("grey-front.webp", 624, 1020) })).doc;
    const r = done(addLookLike(grey, 1));
    expect(pictureLook(r.doc, 2).views[0]?.picture.file).toBe("grey-copy-front.webp");
    expect(r.doc.pictures.get("grey-copy-front.webp")).toBe(grey.pictures.get("grey-front.webp"));
    expect(r.doc.copies.size).toBe(0);
    const like = done(addLookLike(blue(), 0)).doc;
    expect(done(deleteLook(like, 1)).doc.copies.size).toBe(0);
  });

  it("generic: drawn from the app's colours, its id never `generic`", () => {
    const r = done(addGenericLook(blue()));
    expect(r.doc.manifest.looks[1]).toEqual({ kind: "generic", id: "generic-2", title: "Generic", colours: {} });
    expect(r.step).toBe("add a generic look");
    expect(r.said).toBe("Generic look added: drawn from the app's colours until you set its own.");
    expect(r.node).toEqual({ kind: "look", look: 1 });
    // shown on the canvas and in the breadcrumb, as a look added any other way is
    expect(r.show).toEqual({ look: 1, view: 0 });
    expect(done(addGenericLook(blue(), { title: "Plain" })).doc.manifest.looks[1]).toMatchObject({ id: "plain" });
    holds(r.doc);
  });

  it("refused at sixteen looks, in words", () => {
    let doc = blue();
    for (let i = 1; i < 16; i++) doc = done(addGenericLook(doc)).doc;
    expect(refused(addGenericLook(doc))).toBe("A skin holds 16 looks at most.");
    expect(refused(addLookLike(doc, 0))).toBe("A skin holds 16 looks at most.");
    expect(refused(addPictureLook(doc, { title: "Grey", front: picture("g.webp", 1, 1) }))).toBe(
      "A skin holds 16 looks at most.",
    );
  });
});

describe("a look's own fields", () => {
  it("renamed: its title, the id kept; an empty or long title refused", () => {
    const r = done(renameLook(blue(), 0, "Ruby"));
    expect(r.doc.manifest.looks[0]).toMatchObject({ id: "blue", title: "Ruby" });
    expect(r.step).toBe("rename the look Blue to Ruby");
    expect(r.said).toBe("Blue renamed Ruby");
    expect(refused(renameLook(blue(), 0, " "))).toBe("A look needs a title.");
    expect(refused(renameLook(blue(), 0, "x".repeat(41)))).toBe("A look's title is 40 characters at most.");
    holds(r.doc);
  });

  it("its id, by the structure's rules", () => {
    const doc = done(addGenericLook(blue())).doc;
    const r = done(setLookId(doc, 0, "ruby"));
    expect(r.doc.manifest.looks[0]?.id).toBe("ruby");
    expect(r.step).toBe("change Blue's id to ruby");
    expect(refused(setLookId(doc, 0, "Ruby"))).toBe("A look's id is lower-case letters and digits joined by hyphens.");
    expect(refused(setLookId(doc, 0, "generic-2"))).toBe("Generic has the id generic-2 already.");
    holds(r.doc);
  });

  it("its swatch in lower case, or none; a colour of no such form refused", () => {
    const r = done(setLookSwatch(blue(), 0, "#AABBCC"));
    expect(r.doc.manifest.looks[0]?.swatch).toBe("#aabbcc");
    expect(r.step).toBe("set Blue's swatch");
    const none = done(setLookSwatch(blue(), 0, null));
    expect(none.doc.manifest.looks[0]).not.toHaveProperty("swatch");
    expect(none.step).toBe("remove Blue's swatch");
    expect(refused(setLookSwatch(blue(), 0, "blue"))).toBe("A colour as #rrggbb.");
    holds(r.doc);
  });

  it("what it wears, each once, none taking the field out; a generic look's refused", () => {
    const r = done(setLookWears(blue(), 0, ["xpress-on-cover", "xpress-on-cover"]));
    expect(r.doc.manifest.looks[0]).toMatchObject({ wears: ["xpress-on-cover"] });
    expect(r.step).toBe("change what Blue wears");
    expect(done(setLookWears(r.doc, 0, [])).doc.manifest.looks[0]).not.toHaveProperty("wears");
    expect(refused(setLookWears(fold(), 1, ["cover"]))).toBe(
      "A generic look wears nothing: its colours draw the phone.",
    );
    holds(r.doc);
  });

  it("a generic look's colours, each `#rrggbb` or the app's own; a picture look has none", () => {
    const r = done(setLookColour(fold(), 1, "body_top", "#112233"));
    expect(r.doc.manifest.looks[1]).toMatchObject({ colours: { body_top: "#112233" } });
    expect(r.step).toBe("set Plain's Body colour");
    expect(r.said).toBe("Plain's Body colour is #112233 now");
    expect(done(setLookColour(r.doc, 1, "body_top", null)).doc.manifest.looks[1]).toMatchObject({ colours: {} });
    expect(refused(setLookColour(fold(), 0, "body_top", "#112233"))).toBe("Only a generic look has colours.");
    holds(r.doc);
  });
});

describe("a look's kind", () => {
  it("picture to generic: its views and outlines go, its pictures with them; the view shown kept valid", () => {
    const two = done(addPictureLook(blue(), { title: "Grey", front: picture("grey-front.webp", 624, 1020) })).doc;
    const r = done(changeLookKind(two, 1, "generic"));
    expect(r.doc.manifest.looks[1]).toEqual({ kind: "generic", id: "grey", title: "Grey", colours: {} });
    expect(r.doc.pictures.has("grey-front.webp")).toBe(false);
    expect(r.step).toBe("make Grey a generic look");
    expect(r.said).toBe("Grey is a generic look now: its view and outlines were deleted.");
    expect(r.show).toEqual({ look: 1, view: 0 });
    expect(r.doc.manifest.looks[0]).toBe(two.manifest.looks[0]);
    holds(r.doc);
  });

  it("generic to picture: with its front from a picture, its colours gone; asked its front first", () => {
    const poses = ["closed", "open"];
    expect(refused(changeLookKind(fold(), 1, "picture"))).toBe(
      "A picture look starts with its front: choose its picture.",
    );
    const r = done(
      changeLookKind(fold(), 1, "picture", picture("plain-front.webp", 600, 1000), { pose: "open", scale: 9.5, poses }),
    );
    const plain = pictureLook(r.doc, 1);
    expect(plain).toMatchObject({ kind: "picture", id: "plain", title: "Plain" });
    expect(plain).not.toHaveProperty("colours");
    expect(plain.views[0]).toMatchObject({ side: "front", pose: "open", frame: [0, 0, 600, 1000] });
    expect(r.step).toBe("make Plain a picture look");
    expect(r.said).toBe("Plain is a picture look now, with its front.");
    expect(refused(changeLookKind(fold(), 0, "picture"))).toBe("Silver is a picture look already.");
    holds(r.doc);
  });
});

describe("the looks' order and a look taken out", () => {
  it("moved up and down, said with its place; refused past the end", () => {
    const doc = done(addGenericLook(blue())).doc;
    const r = done(moveLook(doc, 1, 0));
    expect(r.doc.manifest.looks.map((l) => l.id)).toEqual(["generic-2", "blue"]);
    expect(r.step).toBe("move Generic up");
    expect(r.said).toBe("Generic moved up: first of 2 looks");
    expect(r.node).toEqual({ kind: "look", look: 0 });
    expect(done(moveLook(r.doc, 0, 1)).step).toBe("move Generic down");
    expect(refused(moveLook(doc, 0, 2))).toBe("There is no place 3 among 2 looks.");
    holds(r.doc);
  });

  it("taken out, its new pictures with it; never the only look", () => {
    expect(refused(deleteLook(blue(), 0))).toBe("A skin needs at least one look.");
    const two = done(addPictureLook(blue(), { title: "Grey", front: picture("grey-front.webp", 624, 1020) })).doc;
    const r = done(deleteLook(two, 1));
    expect(r.doc.manifest.looks.map((l) => l.id)).toEqual(["blue"]);
    expect(r.doc.pictures.size).toBe(0);
    expect(r.step).toBe("delete the look Grey");
    expect(r.said).toBe("Grey deleted. Undo brings it back.");
    expect(r.show).toEqual({ look: 0, view: 0 });
    holds(r.doc);
  });
});

describe("a view", () => {
  it("added on a free slot, its picture the whole frame; a slot taken or none left refused", () => {
    expect(freeSlotsOf(blue(), 0, []).map((s) => s.side)).toEqual([
      "back",
      "left",
      "right",
      "top",
      "bottom",
      "angle",
      "keyboard",
    ]);
    const before = blue();
    const r = done(
      addView(before, 0, { slot: { side: "back" }, picture: picture("blue-back.webp", 400, 840), poses: [] }),
    );
    const back = pictureLook(r.doc, 0).views[1];
    expect(back).toMatchObject({ side: "back", frame: [0, 0, 400, 840], picture: { file: "blue-back.webp" } });
    expect(r.step).toBe("add Blue's back view");
    expect(r.said).toBe("Blue's back added: place its outlines from the structure.");
    expect(r.show).toEqual({ look: 0, view: 1 });
    expect(r.node).toEqual({ kind: "view", look: 0, view: 1 });
    // the front as it was, the same object
    expect(pictureLook(r.doc, 0).views[0]).toBe(pictureLook(before, 0).views[0]);
    expect(refused(addView(blue(), 0, { slot: { side: "front" }, picture: picture("x.webp", 1, 1), poses: [] }))).toBe(
      "Blue has a front view already.",
    );
    holds(r.doc);
  });

  it("added on a phone of several poses with its pose, the scale filled from the look's views", () => {
    const poses = ["closed", "open"];
    expect(freeSlotsOf(fold(), 0, poses)).toContainEqual({ side: "front", pose: "closed" });
    expect(freeSlotsOf(fold(), 0, poses)).not.toContainEqual({ side: "front", pose: "open" });
    expect(
      refused(addView(fold(), 0, { slot: { side: "front", pose: "open" }, picture: picture("x.webp", 1, 1), poses })),
    ).toBe("Silver has an open front view already.");
    expect(refused(addView(fold(), 0, { slot: { side: "left" }, picture: picture("x.webp", 1, 1), poses }))).toBe(
      "On a phone with several poses every view needs a pose and a scale.",
    );
    const r = done(
      addView(fold(), 0, {
        slot: { side: "front", pose: "closed" },
        picture: picture("closed.webp", 600, 1000),
        poses,
      }),
    );
    expect(pictureLook(r.doc, 0).views[2]).toMatchObject({ side: "front", pose: "closed", scale: 9.5 });
    expect(r.step).toBe("add Silver's closed front view");
    holds(r.doc);
  });

  it("its side or pose changed; never onto a slot the look has, nor taking its only front", () => {
    const two = done(
      addView(blue(), 0, { slot: { side: "back" }, picture: picture("blue-back.webp", 400, 840), poses: [] }),
    ).doc;
    const r = done(setViewSlot(two, { look: 0, view: 1 }, { side: "left" }));
    expect(pictureLook(r.doc, 0).views[1]?.side).toBe("left");
    expect(r.step).toBe("make Blue's back its left view");
    expect(r.said).toBe("Blue's back is its left view now");
    expect(refused(setViewSlot(two, { look: 0, view: 1 }, { side: "front" }))).toBe("Blue has a front view already.");
    expect(refused(setViewSlot(two, { look: 0, view: 0 }, { side: "left" }))).toBe(
      "A picture look needs a front view: add another front first.",
    );
    const p = done(setViewSlot(fold(), { look: 0, view: 1 }, { side: "back", pose: ["closed", "open"] }));
    expect(pictureLook(p.doc, 0).views[1]?.pose).toEqual(["closed", "open"]);
    // the front's move leads to closed: its pose cannot become closed
    expect(refused(setViewSlot(fold(), { look: 0, view: 0 }, { side: "front", pose: "closed" }))).toBe(
      "Its move to closed would lead to a pose the view shows: change or delete the move first.",
    );
    holds(r.doc);
    holds(p.doc);
  });

  it("duplicated onto a free slot, its outlines and picture with it", () => {
    const r = done(duplicateView(blue(), { look: 0, view: 0 }, { side: "back" }));
    expect(pictureLook(r.doc, 0).views[1]?.keys).toEqual(pictureLook(blue(), 0).views[0]?.keys);
    // its own picture: a copy of the front's under its own name
    expect(pictureLook(r.doc, 0).views[1]?.picture.file).toBe("blue-back.webp");
    expect([...r.doc.copies]).toEqual([["blue-back.webp", "blue-front.webp"]]);
    expect(r.step).toBe("duplicate Blue's front as its back");
    holds(r.doc);
  });

  it("duplicated with a light's own picture: a copy of that one too, named for the light", () => {
    const doc = blue();
    const front = pictureLook(doc, 0).views[0];
    if (front === undefined) throw new Error("no front");
    const lit = { file: "blue-front-keypad-lit.webp", credit: "A. Person, 2026" };
    front.lights = [{ light: "keypad", lit, outline: front.keys?.[0]?.outline ?? [] }];
    const r = done(duplicateView(doc, { look: 0, view: 0 }, { side: "back" }));
    expect(pictureLook(r.doc, 0).views[1]?.lights?.[0]?.lit).toEqual({ ...lit, file: "blue-back-keypad-lit.webp" });
    expect([...r.doc.copies]).toEqual([
      ["blue-back.webp", "blue-front.webp"],
      ["blue-back-keypad-lit.webp", "blue-front-keypad-lit.webp"],
    ]);
    // taking the view out takes both
    expect(viewLoss(r.doc, { look: 0, view: 1 }).pictures).toBe(2);
    expect([...done(deleteView(r.doc, { look: 0, view: 1 })).doc.copies]).toEqual([]);
    holds(r.doc);
  });

  it("taken out, its new picture with it; never the look's only front", () => {
    expect(refused(deleteView(blue(), { look: 0, view: 0 }))).toBe(
      "A picture look needs a front view: add another front first.",
    );
    const two = done(
      addView(blue(), 0, { slot: { side: "back" }, picture: picture("blue-back.webp", 400, 840), poses: [] }),
    ).doc;
    const r = done(deleteView(two, { look: 0, view: 1 }));
    expect(pictureLook(r.doc, 0).views).toHaveLength(1);
    expect(r.doc.pictures.has("blue-back.webp")).toBe(false);
    expect(r.step).toBe("delete Blue's back");
    expect(r.said).toBe("Blue's back deleted. Undo brings it back.");
    expect(r.show).toEqual({ look: 0, view: 0 });
    holds(r.doc);
  });
});

describe("a shape's own fields", () => {
  const FRONT = { look: 0, view: 0 } as const;

  it("a key renamed to a face name not placed yet; a placed one, and a cap, refused", () => {
    const r = done(renameShape(blue(), { ...FRONT, kind: "key", index: 1 }, "7"));
    expect(viewAt(r.doc, FRONT)?.keys?.[1]?.key).toBe("7");
    expect(r.step).toBe("rename key 4 to 7");
    expect(r.said).toBe("Key 4 is key 7 now");
    expect(refused(renameShape(blue(), { ...FRONT, kind: "key", index: 1 }, "lsk"))).toBe(
      "lsk is placed already: delete it first.",
    );
    expect(refused(renameShape(fold(), { ...FRONT, kind: "cap", index: 0 }, "x"))).toBe(
      "A cap is named by its keys: change them in its properties.",
    );
    holds(r.doc);
  });

  it("a move led to another pose, never one its view shows", () => {
    const move = { ...FRONT, kind: "move", index: 0 } as const;
    expect(refused(renameShape(fold(), move, "open"))).toBe(
      "This view shows open: a move leads to a pose it does not show.",
    );
    const r = done(renameShape(fold(), move, "folded"));
    expect(viewAt(r.doc, FRONT)?.moves?.[0]?.to).toBe("folded");
    expect(r.step).toBe("make move to closed lead to folded");
  });

  it("a screen turned: 0, 90, 180 or 270, 0 left out", () => {
    const r = done(turnScreen(blue(), { ...FRONT, kind: "screen", index: 0 }, 90));
    expect(viewAt(r.doc, FRONT)?.screens?.[0]?.rotate).toBe(90);
    expect(r.step).toBe("turn screen main 90°");
    expect(r.said).toBe("Screen main turned 90°");
    const back = done(turnScreen(r.doc, { ...FRONT, kind: "screen", index: 0 }, 0));
    expect(viewAt(back.doc, FRONT)?.screens?.[0]).not.toHaveProperty("rotate");
    expect(refused(turnScreen(blue(), { ...FRONT, kind: "screen", index: 0 }, 45))).toBe(
      "A screen turns 0, 90, 180 or 270 degrees.",
    );
    holds(r.doc);
  });

  it("a cap's keys, two or more of the view's; its hole taken out", () => {
    const cap = { ...FRONT, kind: "cap", index: 0 } as const;
    const r = done(setCapKeys(fold(), cap, ["1", "2"]));
    expect(viewAt(r.doc, FRONT)?.caps?.[0]?.keys).toEqual(["1", "2"]);
    expect(refused(setCapKeys(fold(), cap, ["1"]))).toBe("A cap carries two keys or more.");
    expect(refused(setCapKeys(fold(), cap, ["1", "9"]))).toBe("9 is no key of this view: place it first.");
    const h = done(removeCapHole(fold(), cap));
    expect(viewAt(h.doc, FRONT)?.caps?.[0]).not.toHaveProperty("hole");
    holds(r.doc);
    holds(h.doc);
  });
});

describe("the operations asked ahead of time", () => {
  it("never throw, whatever they are asked: a look, a view or a shape there is none of", () => {
    const doc = blue();
    const none = { look: 7, view: 7 };
    for (const r of [
      renameLook(doc, 9, "x"),
      setLookId(doc, 9, "x"),
      setLookSwatch(doc, 9, "#000000"),
      setLookWears(doc, 9, []),
      setLookColour(doc, 9, "key", null),
      changeLookKind(doc, 9, "generic"),
      deleteLook(doc, 9),
      moveLook(doc, 9, 0),
      addLookLike(doc, 9),
      addView(doc, 9, { slot: { side: "back" }, picture: picture("x.webp", 1, 1), poses: [] }),
      setViewSlot(doc, none, { side: "back" }),
      deleteView(doc, none),
      duplicateView(doc, none, { side: "back" }),
      renameShape(doc, { ...none, kind: "key", index: 0 }, "x"),
      turnScreen(doc, { ...none, kind: "screen", index: 0 }, 90),
    ]) {
      expect(isRefused(r)).toBe(true);
    }
    expect(freeSlotsOf(doc, 9, [])).toEqual([]);
  });
});
