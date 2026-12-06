// SPDX-License-Identifier: MPL-2.0
// The skin editor's tests' package on `ngfxe.skin/5` (`testPackage`), with a little of everything the editor edits: its
// outlines as rings — key 1 four corners, key 2 an ellipse
// of four smooth points, key 3 a polygon, the power key a bar with a round end (two corners rounded to half its
// height), a cap and its hole, two lights, a move, a hole the cutout cuts (a circle: a square rounded to half its side)
// — each picture with its own rights, the front's a press picture cut from its original; a generic look.

import type { Skin5Package } from "@ngfxe/core";

/** The test package on `ngfxe.skin/5`: a new object each call, so a test may freeze it. */
export function testPackage(): Skin5Package {
  const press = {
    credit: "Test press image",
    terms: "for the tests",
    sources: [{ url: "https://example.org/press" }],
  };
  return {
    schema: "ngfxe.skin/5",
    id: "test-fold",
    title: "A test fold",
    version: 1,
    author: "the tests",
    description: "A package for the editor's tests.",
    fits: ["TF-1"],
    looks: [
      {
        kind: "picture",
        id: "silver",
        title: "Silver",
        views: [
          {
            side: "front",
            pose: "open",
            picture: {
              file: "silver-front.webp",
              ...press,
              original: { file: "silver-front-original.jpg" },
              cutout: {
                holes: [
                  [
                    [290, 60, 10],
                    [310, 60, 10],
                    [310, 80, 10],
                    [290, 80, 10],
                  ],
                ],
              },
            },
            frame: [10, 20, 580, 960],
            scale: 9.5,
            screens: [{ display: "main", rect: [150, 100, 300, 375] }],
            keys: [
              {
                key: "1",
                outline: [
                  [100, 600],
                  [180, 600],
                  [180, 650],
                  [100, 650],
                ],
              },
              {
                key: "2",
                outline: [
                  { at: [340, 625], in: [0, -13.81], out: [0, 13.81], smooth: true },
                  { at: [300, 650], in: [22.09, 0], out: [-22.09, 0], smooth: true },
                  { at: [260, 625], in: [0, 13.81], out: [0, -13.81], smooth: true },
                  { at: [300, 600], in: [-22.09, 0], out: [22.09, 0], smooth: true },
                ],
              },
              {
                key: "3",
                outline: [
                  [420, 600],
                  [500, 600],
                  [500, 650],
                  [420, 650],
                ],
              },
              {
                key: "power",
                outline: [
                  [280, 20],
                  [325, 20, 5],
                  [325, 30, 5],
                  [280, 30],
                ],
                pinned: true,
              },
            ],
            caps: [
              {
                keys: ["up", "down"],
                outline: [
                  [250, 500],
                  [350, 500],
                  [350, 560],
                  [250, 560],
                ],
                hole: [
                  [290, 520],
                  [310, 520],
                  [310, 540],
                  [290, 540],
                ],
              },
            ],
            lights: [
              {
                light: "keypad",
                outline: [
                  [100, 580],
                  [500, 580],
                  [500, 590],
                  [100, 590],
                ],
              },
              {
                light: "display",
                glow: 12,
                outline: [
                  [150, 100],
                  [450, 100],
                  [450, 475],
                  [150, 475],
                ],
              },
            ],
            moves: [
              {
                to: "closed",
                outline: [
                  [10, 20],
                  [590, 20],
                  [590, 60],
                  [10, 60],
                ],
              },
            ],
          },
          {
            side: "back",
            pose: "open",
            picture: { file: "silver-back.webp", ...press },
            frame: [0, 0, 600, 1000],
            scale: 9.5,
          },
        ],
      },
      { kind: "generic", id: "plain", title: "Plain", colours: {} },
    ],
  };
}
