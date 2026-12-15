// SPDX-License-Identifier: MPL-2.0
// The Skins page's words and order: a card's state and the phones it fits (named as Home names them), the packages in
// Home's order of phones, the look a card shows first, the id a duplicate is offered, and when a draft was changed.

import { describe, expect, it } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import {
  byPhone,
  changedWords,
  draftPhone,
  firstLook,
  fitsList,
  fitsOffered,
  fitsWords,
  idLooksRight,
  lookFront,
  lookWords,
  modelLook,
  offeredId,
  phoneName,
  stateWords,
  swatchColour,
} from "./library";

const pkg = (id: string, fits: string[]): SkinPackage => ({
  id,
  title: id,
  built_in: true,
  skins: [],
  fits,
  findings: [],
  files: [],
  front: null,
});
const names: Record<string, string> = { "AB-12": "Demo Phone", "CD-34": "Other Phone", "EF-56": "A Phone" };
const nameOf = (p: string): string | undefined => names[p];

describe("the skin library's words", () => {
  it("says a card's checks and what it fits, each phone as Home names it", () => {
    expect(stateWords({ findings: [] })).toBe("Checks pass");
    expect(stateWords({ findings: ["a", "b"] })).toBe("2 to fix");
    expect(phoneName("AB-12", nameOf)).toBe("Demo Phone (AB-12)");
    expect(phoneName("ZZ-99", nameOf)).toBe("ZZ-99");
    expect(fitsWords({ fits: ["AB-12"] }, nameOf)).toBe("Fits the Demo Phone (AB-12)");
    expect(fitsWords({ fits: ["AB-12", "ZZ-99"] }, nameOf)).toBe("Fits the Demo Phone (AB-12) and the ZZ-99");
    expect(fitsWords({ fits: ["AB-12", "CD-34", "EF-56"] }, nameOf)).toBe(
      "Fits the Demo Phone (AB-12), the Other Phone (CD-34) and the A Phone (EF-56)",
    );
    // a row labelled Fits: the phones alone
    expect(fitsList({ fits: ["AB-12", "ZZ-99"] }, nameOf)).toBe("Demo Phone (AB-12), ZZ-99");
    expect(fitsList({ fits: ["*"] }, nameOf)).toBe("Every phone");
    expect(fitsList({ fits: [] }, nameOf)).toBe("None");
    expect(fitsWords({ fits: ["*"] }, nameOf)).toBe("Fits every phone");
    expect(fitsWords({ fits: [] }, nameOf)).toBe("Fits no phone");
    expect(draftPhone({ fits: ["CD-34"] }, nameOf)).toBe("Other Phone (CD-34)");
    expect(draftPhone({ fits: ["*"] }, nameOf)).toBeNull();
    expect(draftPhone({ fits: [] }, nameOf)).toBeNull();
  });

  it("has a package for a phone offered where one it names is, or where it names none or every one", () => {
    const offers = (p: string) => p === "AB-12";
    expect(fitsOffered({ fits: ["AB-12"] }, offers)).toBe(true);
    expect(fitsOffered({ fits: ["ZZ-99", "AB-12"] }, offers)).toBe(true);
    expect(fitsOffered({ fits: ["ZZ-99"] }, offers)).toBe(false);
    expect(fitsOffered({ fits: ["*"] }, offers)).toBe(true);
    expect(fitsOffered({ fits: [] }, offers)).toBe(true);
  });

  it("orders packages by the phone they fit first, as Home orders its phones, every phone's and none's last", () => {
    const list = [
      pkg("every", ["*"]),
      pkg("other", ["CD-34"]),
      pkg("unnamed", ["ZZ-99"]),
      pkg("demo-1", ["AB-12", "CD-34"]),
      pkg("none", []),
      pkg("a-phone", ["EF-56"]),
      pkg("demo-2", ["AB-12"]),
    ];
    expect(byPhone(list, nameOf).map((p) => p.id)).toEqual([
      "a-phone",
      "demo-1",
      "demo-2",
      "other",
      "unnamed",
      "every",
      "none",
    ]);
  });

  it("shows a card's first picture look, each look's own front, and names a look's chip", () => {
    const looks = {
      ...pkg("p", ["AB-12"]),
      front: "front.webp",
      skins: [
        { id: "plain", title: "Plain", kind: "generic" as const, swatch: [1, 2, 3] as [number, number, number] },
        { id: "green", title: "Green", kind: "picture" as const, swatch: null },
        { id: "blue", title: "", kind: "picture" as const, swatch: null, front: "blue.webp" },
        { id: "box", title: "Box", kind: "model" as const, swatch: null },
      ],
    };
    const [plain, green, blue, box] = looks.skins;
    if (!plain || !green || !blue || !box) throw new Error("four looks");
    expect(firstLook(looks)?.id).toBe("green");
    // a core that names no front per look: the package's own for its first picture look
    expect(lookFront(looks, green)).toBe("front.webp");
    expect(lookFront(looks, blue)).toBe("blue.webp");
    expect(lookFront(looks, plain)).toBeNull();
    expect(firstLook({ skins: [plain] })?.id).toBe("plain");
    expect(lookWords(blue, "My skin")).toBe("My skin");
    expect(lookWords(box, "My skin")).toBe("Box (3D)");
    expect(swatchColour([255, 0, 16])).toBe("#ff0010");
    expect(swatchColour(null)).toBeNull();
  });

  it("pictures a model by the look its default skin names, with the phone's frame in its front", () => {
    const frame: [number, number, number, number] = [10, 20, 300, 600];
    const builtIn = {
      ...pkg("p", ["AB-12"]),
      front: "grey.webp",
      skins: [
        { id: "grey", title: "Grey", kind: "picture" as const, swatch: null, front: "grey.webp", frame },
        { id: "blue", title: "Blue", kind: "picture" as const, swatch: null, front: "blue.webp", frame },
        { id: "plain", title: "Plain", kind: "generic" as const, swatch: null },
      ],
    };
    const mine = { ...builtIn, id: "q", built_in: false };
    expect(modelLook([builtIn], "p/blue")).toEqual({ pkg: builtIn, file: "blue.webp", frame, glass: null });
    // the package alone, or a look it has not: its first
    expect(modelLook([builtIn], "p")?.file).toBe("grey.webp");
    expect(modelLook([builtIn], "p/gone")?.file).toBe("grey.webp");
    // none: no skin named, a package not listed or not built in, a look of no picture
    expect(modelLook([builtIn], "")).toBeNull();
    expect(modelLook([builtIn, mine], "q")).toBeNull();
    expect(modelLook([builtIn], "p/plain")).toBeNull();
    // a core that names no frame: the whole picture
    const old = { ...builtIn, skins: [{ id: "grey", title: "Grey", kind: "picture" as const, swatch: null }] };
    expect(modelLook([old], "p")).toEqual({ pkg: old, file: "grey.webp", frame: null, glass: null });
    // a monochrome phone's empty glass comes with the look's own front
    const glass = { screen: frame, ground: [155, 167, 156] as [number, number, number] };
    const mono = { ...builtIn, skins: builtIn.skins.map((look) => ({ ...look, glass })) };
    expect(modelLook([mono], "p/blue")?.glass).toEqual(glass);
  });

  it("offers a duplicate the original's id with -copy, then -copy-2", () => {
    expect(offeredId("ab-12", [])).toBe("ab-12-copy");
    expect(offeredId("ab-12", ["ab-12-copy"])).toBe("ab-12-copy-2");
    expect(offeredId("ab-12", ["ab-12-copy", "ab-12-copy-2"])).toBe("ab-12-copy-3");
    expect(idLooksRight("ab-12-copy")).toBe(true);
    expect(idLooksRight("Not An Id")).toBe(false);
    expect(idLooksRight("a--b")).toBe(false);
    expect(idLooksRight("a".repeat(64))).toBe(true);
    expect(idLooksRight("a".repeat(65))).toBe(false);
  });

  it("says when a draft was changed", () => {
    const now = 1_000_000_000;
    expect(changedWords({ changed: now - 30_000 }, now)).toBe("changed just now");
    expect(changedWords({ changed: now - 12 * 60_000 }, now)).toBe("changed 12 minutes ago");
    expect(changedWords({ changed: now - 3 * 3_600_000 }, now)).toBe("changed 3 hours ago");
  });
});
