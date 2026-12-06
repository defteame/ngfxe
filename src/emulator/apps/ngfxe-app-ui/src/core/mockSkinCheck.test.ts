// SPDX-License-Identifier: MPL-2.0
// The demo core's check of a skin manifest: a few of the core's lines in its words, an older schema refused as the
// reader refuses it, a text that is no JSON the one error, and each picture view's rows against a face.

import { describe, expect, it } from "vitest";

import { viewKey, type Skin5Package } from "@ngfxe/core";

import { checkDemoSkin, type DemoFace } from "./mockSkinCheck";

const FACE: DemoFace = {
  product: "AB-12",
  displays: ["main"],
  keys: [{ name: "5" }, { name: "power" }, { name: "volup" }],
  lights: [
    { id: "display", group: null },
    { id: "keypad", group: null },
    { id: "grip", group: null },
    { id: "grip.red", group: "grip" },
  ],
};

const picture = (file: string) => ({ file, credit: "a test, 2026", licence: "CC0-1.0" });

const PACKAGE: Skin5Package = {
  schema: "ngfxe.skin/5",
  id: "p",
  title: "P",
  version: 1,
  author: "a",
  fits: ["AB-12"],
  looks: [
    {
      kind: "picture",
      id: "grey",
      title: "Grey",
      views: [
        {
          side: "front",
          picture: picture("front.png"),
          frame: [0, 0, 100, 200],
          keys: [
            {
              key: "5",
              outline: [
                [10, 10],
                [30, 10],
                [30, 30],
                [10, 30],
              ],
            },
            // its corners inside the frame, its curve's top above it
            {
              key: "power",
              outline: [{ at: [60, 4], out: [10, -12] }, { at: [90, 4], in: [-10, -12] }, [90, 20], [60, 20]],
            },
          ],
        },
        { side: "back", picture: picture("back.png"), frame: [0, 0, 100, 200] },
      ],
    },
  ],
};

describe("the demo core's skin check", () => {
  it("says a key whose drawing leaves its frame, and the keys no view places, each where it points, in the core's words", () => {
    const c = checkDemoSkin(JSON.stringify(PACKAGE), "ab12-0100", FACE);
    expect(c.findings).toEqual([
      {
        words: "look `grey`, view `front`: the key `power` leaves the frame",
        error: true,
        skin: 0,
        view: 0,
        shape: { kind: "key", index: 1 },
      },
      {
        words: "Grey has no place for the key volup. The phone's menu still offers it.",
        error: false,
        skin: 0,
        about: { kind: "keys", names: ["volup"] },
      },
    ]);
    expect(c.board).toBe("ab12-0100");
    // with no face, no rows and no note
    expect(checkDemoSkin(JSON.stringify(PACKAGE)).findings).toHaveLength(1);
  });

  it("gives each picture view's rows against a face: keys by name, lights by their groups, names it lacks", () => {
    const m: Skin5Package = {
      ...PACKAGE,
      looks: [
        {
          kind: "picture",
          id: "grey",
          title: "Grey",
          views: [
            {
              side: "front",
              picture: picture("front.png"),
              frame: [0, 0, 100, 200],
              screens: [
                { display: "main", rect: [10, 10, 40, 40] },
                { display: "cover", rect: [10, 60, 20, 20] },
              ],
              keys: [
                {
                  key: "5",
                  outline: [
                    [10, 100],
                    [20, 100],
                    [20, 110, 4],
                    [10, 110],
                  ],
                },
                {
                  key: "power",
                  outline: [
                    [30, 100],
                    [40, 100],
                    [40, 110],
                    [30, 110],
                  ],
                },
                {
                  key: "x",
                  outline: [
                    [50, 100],
                    [60, 100],
                    [60, 110],
                    [50, 110],
                  ],
                },
              ],
              lights: [
                {
                  light: "grip",
                  outline: [
                    [0, 0],
                    [5, 0],
                    [5, 5],
                    [0, 5],
                  ],
                },
              ],
            },
          ],
        },
      ],
    };
    const c = checkDemoSkin(JSON.stringify(m), undefined, FACE);
    expect(c.views).toEqual([
      {
        skin: 0,
        view: 0,
        rows: [
          { kind: "display", name: "main", function: null, state: "placed", shapes: [0] },
          { kind: "display", name: "cover", function: null, state: "not_on_phone", shapes: [1] },
          { kind: "key", name: "5", function: null, state: "placed", shapes: [0] },
          { kind: "key", name: "power", function: null, state: "placed", shapes: [1] },
          { kind: "key", name: "volup", function: null, state: "unplaced", shapes: [] },
          { kind: "key", name: "x", function: null, state: "not_on_phone", shapes: [2] },
          { kind: "light", name: "keypad", function: null, state: "unplaced", shapes: [] },
          { kind: "light", name: "grip", function: null, state: "placed", shapes: [0] },
        ],
      },
    ]);
  });

  it("gives a phone of several poses a row for each pose, placed where the view shows it", () => {
    const face: DemoFace = { ...FACE, poses: ["closed", "open"] };
    const m: Skin5Package = {
      ...PACKAGE,
      looks: [
        {
          kind: "picture",
          id: "grey",
          title: "Grey",
          views: [
            { side: "front", pose: "closed", picture: picture("closed.png"), frame: [0, 0, 100, 200], scale: 10 },
            {
              side: "back",
              pose: ["closed", "open"],
              picture: picture("back.png"),
              frame: [0, 0, 100, 200],
              scale: 10,
            },
          ],
        },
      ],
    };
    const poses = checkDemoSkin(JSON.stringify(m), undefined, face).views.map((v) =>
      v.rows.filter((r) => r.kind === "pose").map((r) => [r.name, r.state]),
    );
    expect(poses).toEqual([
      [
        ["closed", "placed"],
        ["open", "unplaced"],
      ],
      [
        ["closed", "placed"],
        ["open", "placed"],
      ],
    ]);
    expect(m.looks[0]?.kind === "picture" ? m.looks[0].views.map(viewKey) : []).toEqual([
      "front@closed",
      "back@closed+open",
    ]);
    // on a phone of one pose: each pose the view names is one the phone lacks
    const bar = checkDemoSkin(JSON.stringify(m), undefined, FACE).views.map((v) =>
      v.rows.filter((r) => r.kind === "pose").map((r) => [r.name, r.state]),
    );
    expect(bar).toEqual([
      [["closed", "not_on_phone"]],
      [
        ["closed", "not_on_phone"],
        ["open", "not_on_phone"],
      ],
    ]);
  });

  it("refuses a manifest of an older schema in the reader's words, and says a text that is no JSON as its one error", () => {
    const old = checkDemoSkin(JSON.stringify({ ...PACKAGE, schema: "ngfxe.skin/4" }), undefined, FACE);
    expect(old.findings).toEqual([
      {
        words: "made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only.",
        error: true,
        field: "schema",
      },
    ]);
    expect(old.views).toEqual([]);
    const c = checkDemoSkin("{");
    expect(c.findings).toHaveLength(1);
    expect(c.findings[0]?.error).toBe(true);
    expect(c.findings[0]?.words).toMatch(/^skin\.json is not JSON: /);
    expect(c.board).toBeNull();
  });
});
