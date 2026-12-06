// SPDX-License-Identifier: MPL-2.0
// The unit tests' skins: a bar phone's face with a screen of its size, and a picture look of one front view from a
// picture's size, its frame and where it draws the main display (the built-in packages' own are in the contract's
// faces, `@ngfxe/core/skin-cases.json`).

import type { Face, Skin, SkinRect } from "../core/types";

/** A bar phone's face: its keys (none by default), a screen of `w × h`, its skins. */
export function barFace(w = 128, h = 128, skins: Skin[] = [], names: string[] = []): Face {
  return {
    names,
    kinds: names.map((n) => (["charger", "headset", "simout"].includes(n) ? "plug" : "press")),
    functions: names.map(() => []),
    lcd_w: w,
    lcd_h: h,
    title: "t",
    about: "",
    displays: [{ id: "main", w, h }],
    form: "bar",
    poses: [],
    skins,
    connectors: [],
    lights: [],
  };
}

/** A picture look of one front view: a picture of `size`, its `frame`, the main display at `screen`. */
export function photoSkin(size: [number, number], frame: SkinRect, screen: SkinRect): Skin {
  return {
    package: "test",
    id: "main",
    kind: "picture",
    installed: false,
    title: "",
    package_title: "a test photo",
    swatch: null,
    views: [
      {
        id: "front",
        side: "front",
        poses: [],
        title: "Front",
        credit: "a test, 2026",
        file: "front.png",
        sha256: "",
        bytes: 0,
        format: "png",
        size,
        frame,
        scale: null,
        screens: [{ display: 0, rect: screen, rotate: 0 }],
        keys: [],
        moves: [],
      },
    ],
    colours: [],
  };
}
