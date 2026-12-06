// SPDX-License-Identifier: MPL-2.0
// The package's structure read from the document (`./structure.ts`): its rows and their ids, the look id's rules and a
// new look's id, and what a deletion or a kind change would take out (`./structureOps.ts`'s losses).

import { describe, expect, it } from "vitest";

import type { Skin5Package } from "@ngfxe/core";

import { docOf } from "./document";
import { lookIdFrom, lookIdRefusal, nameNodeId, nodeId, packageTreeOf, sameNode, shapeNodeId } from "./structure";
import { kindLoss, lookLoss, losesWork, viewLoss } from "./structureOps";

const RING: [number, number][] = [
  [10, 10],
  [20, 10],
  [20, 20],
];

/** A clamshell's package: a picture look of three views (two poses, a back in both) sharing a picture, and a generic
 *  look. */
const PKG: Skin5Package = {
  schema: "ngfxe.skin/5",
  id: "demo-poses",
  title: "Demo two-pose phone",
  version: 1,
  author: "the demo",
  fits: ["EF-56"],
  looks: [
    {
      kind: "picture",
      id: "silver",
      title: "Silver",
      swatch: "#b8bec8",
      views: [
        {
          side: "front",
          pose: "closed",
          picture: { file: "closed.svg", credit: "the demo" },
          frame: [0, 0, 100, 200],
          scale: 10,
          screens: [{ display: "sub", rect: [10, 10, 30, 20] }],
          keys: [
            { key: "volup", outline: RING },
            { key: "voldown", outline: RING },
          ],
          moves: [{ to: "open", outline: RING }],
        },
        {
          side: "front",
          pose: "open",
          picture: { file: "open.svg", credit: "the demo" },
          frame: [0, 0, 100, 300],
          scale: 10,
          keys: [{ key: "1", outline: RING }],
          caps: [{ keys: ["1", "2"], outline: RING }],
        },
        {
          side: "back",
          pose: ["closed", "open"],
          picture: { file: "closed.svg", credit: "the demo" },
          frame: [0, 0, 100, 200],
          scale: 10,
        },
      ],
    },
    { kind: "generic", id: "plain", title: "Plain", colours: {} },
  ],
};

describe("the package's structure", () => {
  it("reads the package, its looks and a picture look's views from the document", () => {
    const t = packageTreeOf(docOf(PKG));
    expect(t.title).toBe("Demo two-pose phone");
    expect(t.fits).toEqual(["EF-56"]);
    expect(t.looks.map((l) => [l.kind, l.id, l.title, l.swatch, l.holds])).toEqual([
      ["picture", "silver", "Silver", "#b8bec8", "3 views"],
      ["generic", "plain", "Plain", null, "colours"],
    ]);
    const views = t.looks[0]?.views ?? [];
    expect(views.map((v) => [v.words, v.keys, v.shapes])).toEqual([
      ["Closed · Front", 2, 4],
      ["Open · Front", 1, 2],
      ["Closed, open · Back", 0, 0],
    ]);
    expect(views[2]?.ref).toEqual({ look: 0, view: 2 });
    expect(t.looks[1]?.views).toEqual([]);
  });

  it("gives each row an id of its own", () => {
    expect(nodeId({ kind: "package" })).toBe("package");
    expect(nodeId({ kind: "look", look: 1 })).toBe("look:1");
    expect(nodeId({ kind: "view", look: 0, view: 2 })).toBe("view:0/2");
    expect(nodeId({ kind: "list", look: 0, view: 2, list: "key" })).toBe("list:0/2/key");
    expect(shapeNodeId({ kind: "key", index: 4 })).toBe("shape:key:4");
    expect(nameNodeId("key", "volup")).toBe("name:key:volup");
    expect(sameNode({ kind: "look", look: 1 }, { kind: "look", look: 1 })).toBe(true);
    expect(sameNode({ kind: "look", look: 1 }, null)).toBe(false);
  });

  it("keeps a look's id to the format's rules, and makes a new look's from its title", () => {
    const doc = docOf(PKG);
    expect(lookIdRefusal(doc, 0, "silver-2")).toBeNull();
    expect(lookIdRefusal(doc, 0, "Silver")).toMatch(/lower-case/);
    expect(lookIdRefusal(doc, 0, "a".repeat(33))).toMatch(/32 letters/);
    expect(lookIdRefusal(doc, 0, "generic")).toMatch(/Generic skin/);
    expect(lookIdRefusal(doc, 0, "plain")).toBe("Plain has the id plain already.");
    expect(lookIdFrom(doc, "Dark grey")).toBe("dark-grey");
    expect(lookIdFrom(doc, "Silver")).toBe("silver-2");
    expect(lookIdFrom(doc, "Generic")).toBe("generic-2");
    expect(lookIdFrom(doc, "…")).toBe("look");
  });

  it("counts what taking a look or a view out, or a kind change, takes with it", () => {
    const doc = docOf(PKG);
    // the look: its three views, their six outlines, its two pictures
    expect(lookLoss(doc, 0)).toEqual({ views: 3, outlines: 6, pictures: 2 });
    // the open front: its picture is its own; the back's is the closed front's too
    expect(viewLoss(doc, { look: 0, view: 1 })).toEqual({ views: 1, outlines: 2, pictures: 1 });
    expect(viewLoss(doc, { look: 0, view: 2 })).toEqual({ views: 1, outlines: 0, pictures: 0 });
    expect(losesWork(viewLoss(doc, { look: 0, view: 2 }))).toBe(false);
    // a picture look made generic loses its views; a generic one made a picture look loses nothing placed
    expect(kindLoss(doc, 0, "generic")).toEqual(lookLoss(doc, 0));
    expect(losesWork(kindLoss(doc, 1, "picture"))).toBe(false);
    expect(lookLoss(doc, 1)).toEqual({ views: 0, outlines: 0, pictures: 0 });
  });
});
