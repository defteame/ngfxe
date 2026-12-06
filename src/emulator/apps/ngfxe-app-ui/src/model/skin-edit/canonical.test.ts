// SPDX-License-Identifier: MPL-2.0
// A manifest's canonical text (`./canonical.ts`): every built-in package's manifest written back byte for byte (where
// the assets are checked out beside the app), and a small manifest's text by the rules.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { canonicalText } from "./canonical";

/** The built-in packages' folder, where the assets are checked out. */
const SKINS = join(import.meta.dirname, "..", "..", "..", "..", "..", "..", "..", "modules", "ngfxe-assets", "skins");

describe("a manifest's canonical text", () => {
  it("writes each object's fields in the format's order, whatever order they were set in", () => {
    const m = {
      looks: [
        {
          views: [
            {
              keys: [
                {
                  outline: [
                    [0, 0],
                    [1, 0],
                    [1, 1],
                  ],
                  pinned: true,
                  key: "5",
                },
              ],
              frame: [0, 0, 10, 10],
              side: "front",
              screens: [{ rotate: 90, display: "main", rect: [1, 1, 4, 5] }],
              picture: { licence: "CC0-1.0", file: "f.webp", credit: "c" },
            },
          ],
          swatch: "#000000",
          title: "T",
          id: "t",
          kind: "picture",
        },
        { colours: { label: "#111111", body_top: "#222222" }, title: "G", kind: "generic", id: "g" },
      ],
      fits: ["X-1"],
      id: "p",
      schema: "ngfxe.skin/5",
    };
    const text = canonicalText(m);
    // each field's first place from where its object starts
    const order = (keys: string[]) => {
      const from = text.indexOf(`"${keys[0] ?? ""}"`);
      return keys.map((k) => text.indexOf(`"${k}"`, from));
    };
    const rising = (xs: number[]) => xs.every((x, i) => i === 0 || x > (xs[i - 1] ?? -1));
    expect(rising(order(["schema", "id", "fits", "looks"]))).toBe(true);
    expect(rising(order(["kind", "id", "title", "swatch", "views"]))).toBe(true);
    expect(rising(order(["side", "picture", "frame", "screens", "keys"]))).toBe(true);
    expect(rising(order(["file", "credit", "licence"]))).toBe(true);
    const lines = text.split("\n").map((l) => l.trim());
    const after = (a: string, b: string) => lines[lines.indexOf(a) + 1] === b;
    expect(after('"display": "main",', '"rect": [1, 1, 4, 5],')).toBe(true);
    expect(after('"rect": [1, 1, 4, 5],', '"rotate": 90')).toBe(true);
    expect(after('"key": "5",', '"pinned": true,')).toBe(true);
    expect(after('"pinned": true,', '"outline": [')).toBe(true);
    expect(text.indexOf('"body_top"')).toBeLessThan(text.indexOf('"label"'));
  });

  it("writes every built-in package's manifest back as it is", () => {
    if (!existsSync(SKINS)) return;
    const files = readdirSync(SKINS)
      .map((d) => join(SKINS, d, "skin.json"))
      .filter((f) => existsSync(f));
    expect(files.length).toBeGreaterThan(0);
    for (const f of files) {
      const text = readFileSync(f, "utf8");
      expect(canonicalText(JSON.parse(text))).toBe(text);
    }
  });

  it("writes fields a line each, an outline's points one a line, and lists of numbers or words on one line", () => {
    const m = {
      schema: "ngfxe.skin/5",
      fits: ["TF-1"],
      looks: [
        {
          kind: "picture",
          views: [
            {
              side: "front",
              picture: { file: "front.webp", cutout: {} },
              frame: [10, 20, 580, 960],
              keys: [
                {
                  key: "1",
                  pinned: undefined,
                  outline: [[100, 600], [180, 600, 4], { at: [180, 650], in: [0, -2] }],
                },
              ],
            },
          ],
        },
      ],
    };
    expect(canonicalText(m)).toBe(
      [
        "{",
        '  "schema": "ngfxe.skin/5",',
        '  "fits": ["TF-1"],',
        '  "looks": [',
        "    {",
        '      "kind": "picture",',
        '      "views": [',
        "        {",
        '          "side": "front",',
        '          "picture": {',
        '            "file": "front.webp",',
        '            "cutout": {}',
        "          },",
        '          "frame": [10, 20, 580, 960],',
        '          "keys": [',
        "            {",
        '              "key": "1",',
        '              "outline": [',
        "                [100, 600],",
        "                [180, 600, 4],",
        '                {"at": [180, 650], "in": [0, -2]}',
        "              ]",
        "            }",
        "          ]",
        "        }",
        "      ]",
        "    }",
        "  ]",
        "}",
        "",
      ].join("\n"),
    );
  });
});
