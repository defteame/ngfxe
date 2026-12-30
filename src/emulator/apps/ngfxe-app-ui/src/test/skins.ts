// SPDX-License-Identifier: MPL-2.0
// The unit tests' skins: a bar phone's face with a screen of its size, and a picture look of one front view from a
// picture's size, its frame and where it draws the main display (the built-in packages' own are in the contract's
// faces, `@ngfxe/core/skin-cases`).

import type { FaceGlass } from "@ngfxe/core";

import type { Face, Skin, SkinRect } from "../core/types";

/** A monochrome display's glass: cells of 0.32 × 0.42 mm, dark on grey-green unlit and on pale blue lit. */
export const GLASS: FaceGlass = {
  pitch: [320, 420],
  round: [1300, 1900, 800, 500],
  ground: [155, 167, 156],
  ink: [41, 47, 47],
  ground_lit: [217, 225, 244],
  ink_lit: [42, 40, 74],
  detail: {
    line: [12, 12],
    shadow: [75, 140],
    blur: 100,
    dark: 75,
    own_light: 40,
    clear: 60,
    grain: 30,
    grain_light: 53,
  },
};

/** A bar phone's face with a monochrome display of 84 × 48 cells. */
export function monoFace(skins: Skin[] = [], names: string[] = []): Face {
  return { ...barFace(84, 48, skins, names), displays: [{ id: "main", w: 84, h: 48, glass: GLASS }] };
}

/** A bar phone's face: its keys (none by default), a screen of `w × h`, its skins. */
export function barFace(w = 128, h = 128, skins: Skin[] = [], names: string[] = []): Face {
  return {
    names,
    kinds: names.map((n) => (["charger", "headset", "simout"].includes(n) ? "plug" : "press")),
    functions: names.map((n) => (n === "power" ? ["power"] : [])),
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
    abilities: {
      multimedia: true,
      java: true,
      browser: true,
      html: true,
      pages_end_browser: false,
      pages_slow: false,
      long_start_s: null,
      files: true,
      lists: { contacts: true, messages: true, calendar: true, calls: true },
      content: true,
      folders: true,
      camera: true,
      infrared: true,
      packet_data: true,
      battery_charge: true,
      mail: "no",
      stream: "no",
      sync: "no",
    },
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
