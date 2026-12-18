// SPDX-License-Identifier: MPL-2.0
// The drawn phone's places: the board's keys only, each once, a place the board lacks empty, a key without a place in
// the panel (of a phone that opens, the keys its pose reaches); a picture's display lands on the screen's device pixels
// exactly. Where each place is drawn: `./drawn.test.ts`; what the scene makes of them: `./scene.test.ts`.

import type { FaceGlass } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import type { Face } from "../../core/types";
import { keyName, keyRank, keyTitle, keyWords } from "./keys";
import { GLASS, monoFace } from "../../test/skins";
import {
  clampScale,
  drawnKeys,
  glassMargin,
  glassRound,
  onItsSide,
  photoGeometry,
  photoScale,
  turnedSides,
  type PhotoPlace,
} from "./layout";

const DCT4 = [
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "7",
  "8",
  "9",
  "*",
  "0",
  "#",
  "lsk",
  "rsk",
  "up",
  "down",
  "left",
  "right",
  "send",
  "end",
  "volup",
  "voldown",
  "power",
  "hook",
  "charger",
  "headset",
  "simout",
];
const kindsOf = (names: string[]) =>
  names.map((n) => (["charger", "headset", "simout"].includes(n) ? "plug" : "press")) as Face["kinds"];

describe("the drawn phone's keys", () => {
  it("places the board's whole key set, each once", () => {
    const k = drawnKeys(DCT4, kindsOf(DCT4));
    expect(k.power).toBe(22);
    expect([k.volup, k.voldown]).toEqual([20, 21]);
    expect([k.lsk, k.rsk, k.send, k.end]).toEqual([12, 13, 18, 19]);
    expect(k.nav).toEqual({ up: 14, down: 15, left: 16, right: 17 });
    expect(k.digits).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    expect(k.connectors).toEqual([
      { key: 24, plug: true },
      { key: 25, plug: true },
      { key: 23, plug: false },
      { key: 26, plug: true },
    ]);
    expect(k.others).toEqual([]);
  });

  it("places only the keys a pose reaches, and lists every plug whatever the pose", () => {
    const reached = new Set([20, 21, 22]);
    const k = drawnKeys(DCT4, kindsOf(DCT4), reached);
    expect([k.volup, k.voldown, k.power]).toEqual([20, 21, 22]);
    expect([k.lsk, k.rsk, k.send, k.end]).toEqual([undefined, undefined, undefined, undefined]);
    expect(k.nav).toEqual({});
    expect(k.digits.every((d) => d === undefined)).toBe(true);
    expect(k.connectors.map((c) => c.key)).toEqual([24, 25, 23, 26]);
    expect(k.others).toEqual([]);
    // every key reached: as with no pose
    expect(drawnKeys(DCT4, kindsOf(DCT4), new Set(DCT4.map((_, i) => i)))).toEqual(drawnKeys(DCT4, kindsOf(DCT4)));
  });

  it("places a five-way key's centre and a push-to-talk key (the 5140's board)", () => {
    const names = [...DCT4.slice(0, 23), "select", "ptt"];
    const k = drawnKeys(names, kindsOf(names));
    expect([k.select, k.ptt]).toEqual([23, 24]);
    expect(k.others).toEqual([]);
    // a four-way key: no centre
    expect(drawnKeys(DCT4, kindsOf(DCT4)).select).toBeUndefined();
  });

  it("leaves a place empty when the board lacks its key, and puts a new key in the panel", () => {
    const names = ["5", "lsk", "camera", "power", "slide", "5"];
    const kinds = ["press", "press", "press", "press", "plug", "press"] as Face["kinds"];
    const k = drawnKeys(names, kinds);
    expect(k.digits.filter((d) => d !== undefined)).toEqual([0]);
    expect(k.digits[4]).toBe(0);
    expect(k.rsk).toBeUndefined();
    expect(k.volup).toBeUndefined();
    expect(k.nav).toEqual({});
    expect(k.others).toEqual([
      { key: 2, plug: false },
      { key: 4, plug: true },
      { key: 5, plug: false },
    ]);
  });
});

const skin: PhotoPlace = { view: { frame: [100, 150, 700, 1700] }, screen: [301, 402, 255, 257] };

describe("the photo's geometry", () => {
  it("lands the display on the screen's device pixels", () => {
    for (const scale of [1, 2, 3, 5]) {
      const g = photoGeometry({ lcd_w: 128, lcd_h: 160 }, skin, scale);
      expect([g.lcdW, g.lcdH]).toEqual([128 * scale, 160 * scale]);
      const [x0, y0, x1, y1] = g.src;
      const sx = g.photoW / (x1 - x0);
      const sy = g.photoH / (y1 - y0);
      // the display's corners, in window pixels, are the screen's
      expect((skin.screen[0] - x0) * sx).toBeCloseTo(g.lcdX, 6);
      expect((skin.screen[1] - y0) * sy).toBeCloseTo(g.lcdY, 6);
      expect(skin.screen[2] * sx).toBeCloseTo(g.lcdW, 6);
      expect(skin.screen[3] * sy).toBeCloseTo(g.lcdH, 6);
      expect(Number.isInteger(g.photoW) && Number.isInteger(g.lcdX)).toBe(true);
    }
  });

  it("lands a display the view shows on its side on its box turned: its height across, its width down", () => {
    // a phone photographed on its side: the 128 × 160 display's box 160 wide and 128 high
    const side: PhotoPlace = { ...skin, screen: [301, 402, 320, 256], rotate: 90 };
    for (const rotate of [90, 270]) {
      const g = photoGeometry({ lcd_w: 128, lcd_h: 160 }, { ...side, rotate }, 2);
      expect([g.lcdW, g.lcdH]).toEqual([320, 256]);
      const [x0, , x1] = g.src;
      expect(side.screen[2] * (g.photoW / (x1 - x0))).toBeCloseTo(g.lcdW, 6);
    }
    // half a turn keeps its shape
    const upside = photoGeometry({ lcd_w: 128, lcd_h: 160 }, { ...skin, rotate: 180 }, 2);
    expect([upside.lcdW, upside.lcdH]).toEqual([256, 320]);
    expect([onItsSide(90), onItsSide(270), onItsSide(180), onItsSide(0), onItsSide(undefined)]).toEqual([
      true,
      true,
      false,
      false,
      false,
    ]);
  });
});

describe("a monochrome display's photo", () => {
  // 84 × 48 cells of 0.32 × 0.42 mm, a 4:3 place in a photo
  const face = monoFace();
  const ROUND_WIDE: FaceGlass["round"] = [1300, 5000, 800, 500];
  const place: PhotoPlace = { view: { frame: [10, 2, 482, 1032] }, screen: [113, 253, 280, 210] };

  it("keeps its shape at every scale, the cells' height the core's, the screen in the middle of its place", () => {
    const high = [63, 126, 192, 252, 315, 384, 432, 504];
    high.forEach((h, i) => {
      const n = i + 1;
      const g = photoGeometry(face, place, n);
      expect([g.lcdW, g.lcdH], `scale ${String(n)}`).toEqual([84 * n, h]);
      // as many photo pixels a device pixel down as across: the width of the cells gives both
      const s = (84 * n) / 280;
      expect([g.photoW, g.photoH]).toEqual([Math.round(482 * s), Math.round(1032 * s)]);
      const [x0, y0, x1, y1] = g.src;
      expect(g.photoW / (x1 - x0)).toBeCloseTo(s, 9);
      expect(g.photoH / (y1 - y0)).toBeCloseTo(s, 9);
      // the middle of the screen on the middle of its place
      expect(x0 + (g.lcdX + g.lcdW / 2) / s).toBeCloseTo(113 + 280 / 2, 6);
      expect(y0 + (g.lcdY + g.lcdH / 2) / s).toBeCloseTo(253 + 210 / 2, 6);
      expect(Number.isInteger(g.lcdX) && Number.isInteger(g.lcdY)).toBe(true);
    });
    expect(photoScale(face, place)).toBeCloseTo(84 / 280, 9);
  });

  it("keeps its shape on its side", () => {
    const side: PhotoPlace = { view: { frame: [0, 0, 1000, 480] }, screen: [300, 100, 210, 280], rotate: 90 };
    const g = photoGeometry(face, side, 3);
    expect([g.lcdW, g.lcdH]).toEqual([192, 252]);
    expect([g.photoW, g.photoH]).toEqual([900, 432]);
    expect(photoScale(face, side)).toBeCloseTo(84 / 280, 9);
  });

  it("has its glass drawn round the cells, a tenth of their width; a colour display none", () => {
    expect([1, 2, 3, 8].map((n) => glassMargin(face, n))).toEqual([8, 17, 25, 67]);
    expect(glassMargin({ lcd_w: 128, lcd_h: 160 }, 3)).toBe(0);
    // and never less than the phone's window shows
    const wide = { ...face, displays: [{ id: "main", w: 84, h: 48, glass: { ...GLASS, round: ROUND_WIDE } }] };
    expect(glassMargin(wide, 3)).toBe(47);
  });

  it("shows as much of it as the phone's window, each side its own", () => {
    // 0.32 mm a cell: 1.3, 1.9, 0.8 and 0.5 mm are 4.1, 5.9, 2.5 and 1.6 cells
    expect([1, 2, 3, 8].map((n) => glassRound(face, n))).toEqual([
      [4, 6, 3, 2],
      [8, 12, 5, 3],
      [12, 18, 8, 5],
      [33, 48, 20, 13],
    ]);
    expect(glassRound({ lcd_w: 128, lcd_h: 160 }, 3)).toEqual([0, 0, 0, 0]);
  });

  it("takes each side along as the display is turned", () => {
    // left, top, right, bottom: a quarter turn clockwise puts the display's bottom on the left, its left on top
    expect([0, 90, 180, 270, undefined].map((r) => turnedSides([1, 2, 3, 4], r))).toEqual([
      [1, 2, 3, 4],
      [4, 1, 2, 3],
      [3, 4, 1, 2],
      [2, 3, 4, 1],
      [1, 2, 3, 4],
    ]);
  });

  it("sizes its photo by its cells' width, a colour one by both its sides", () => {
    expect(photoScale({ lcd_w: 128, lcd_h: 160 }, { screen: [0, 0, 64, 160] })).toBe(1.5);
  });
});

describe("a scale", () => {
  it("is kept to 1..8", () => {
    expect(clampScale(0)).toBe(1);
    expect(clampScale(9)).toBe(8);
    expect(clampScale(3.7)).toBe(3);
  });
});

describe("the keys' names", () => {
  it("are the recorded titles, led by the words written on a key when the title does not hold them", () => {
    expect(keyTitle("lsk")).toBe("Left soft key");
    expect(keyTitle("camera")).toBe("camera");
    expect(keyName("1")).toBe("Key 1");
    expect(keyName("2")).toBe("2 abc, Key 2");
    expect(keyName("0")).toBe("Key 0");
    expect(keyName("*")).toBe("Star key");
    expect(keyName("send")).toBe("Send, Call key");
    expect(keyName("end")).toBe("End key");
    expect(keyName("clear")).toBe("Clear key");
    expect(keyName("power")).toBe("Power key");
    expect(keyName("volup")).toBe("Volume up");
    expect(keyName("ptt")).toBe("PTT, Push-to-talk key");
    expect(keyName("up")).toBe("Navigation key: up");
    expect(keyRank("1")).toBe(0);
    expect(keyRank("select")).toBe(13);
    expect(keyRank("simout")).toBe(29);
    expect(keyRank("camera")).toBe(1000);
  });

  it("call the middle key as the guides do, and a key by its phone's guide where that has words of its own", () => {
    // the 3220's, 5140's, 6020's and 6230's guides: the middle selection key
    expect(keyTitle("select")).toBe("Middle selection key");
    expect(keyName("select")).toBe("Middle selection key");
    expect(keyWords("select")).toBe("middle selection key");
    // a guide that calls it the Navi key, in a sentence too; the other keys as ever
    const face = { names: ["1", "select", "volup"], titles: [null, "Navi key", null] };
    expect(keyTitle("select", face)).toBe("Navi key");
    expect(keyName("select", face)).toBe("Navi key");
    expect(keyWords("select", face)).toBe("Navi key");
    expect(keyName("1", face)).toBe("Key 1");
    expect(keyWords("volup", face)).toBe("volume up key");
    // a face that carries no titles, or a key it does not have
    expect(keyTitle("select", { names: ["select"] })).toBe("Middle selection key");
    expect(keyTitle("lsk", face)).toBe("Left soft key");
  });

  it("read in a sentence in lower case, but for an acronym, and in their own words where the title does not read", () => {
    expect(["charger", "hook", "simout", "5", "lsk", "ptt", "up", "volup", "camera"].map((n) => keyWords(n))).toEqual([
      "charger",
      "headset button",
      "SIM card",
      "key 5",
      "left soft key",
      "push-to-talk key",
      "navigation key up",
      "volume up key",
      "camera",
    ]);
  });
});
