// SPDX-License-Identifier: MPL-2.0
// The list of keys (`./keys.ts`): their names for people; where each key of every phone is on it
// (`@ngfxe/core/key-faces`: each phone's keys, written by `cargo xtask gen ts` from its key set), a place of its own for
// each a person presses; what becomes of a key the list does not know; the edges' tooltips; and the power key. Where
// each place is drawn: `./drawn.test.ts`.

import { EVERY_KEY_FACE, KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { barFace } from "../../test/skins";
import {
  connectorsOf,
  edgeTip,
  hasPowerKey,
  keyInfo,
  keyName,
  keyPlaces,
  keyTitle,
  KEYS,
  keyWords,
  placeOrder,
  powerKeyOf,
  tipSide,
  type KeyPlace,
} from "./keys";

const said = (p: KeyPlace | null | undefined) => (p ? JSON.stringify(p) : null);

describe("the list of keys", () => {
  it("has a key once, a place for one key, and for each key what a person reads", () => {
    expect(new Set(KEYS.map((k) => k.name)).size).toBe(KEYS.length);
    const places = KEYS.flatMap((k) => (k.place ? [placeOrder(k.place)] : []));
    expect(new Set(places).size).toBe(places.length);
    for (const k of KEYS) {
      expect(k.title, k.name).not.toBe("");
      // a sign or a label
      expect(k.mark ?? k.label, k.name).not.toBe("");
    }
  });
});

describe.each(KEY_FACES)("the keys of the $title", (face) => {
  const places = keyPlaces(face);

  it("are all known, each in its own place, and only a connector in none", () => {
    face.names.forEach((name, k) => {
      const info = keyInfo(name);
      expect(info, `${name} is not in the list of keys`).toBeDefined();
      // its phone's place, else its usual one: never a spare one
      expect(said(places[k]), name).toBe(said(face.places?.[k] ?? info?.place));
      expect(places[k] === null, name).toBe(face.kinds[k] === "plug" || name === "hook");
    });
    const taken = places.flatMap((p) => (p === null ? [] : [placeOrder(p)]));
    expect(new Set(taken).size).toBe(taken.length);
    expect(connectorsOf(face).toSorted((a, b) => a - b)).toEqual(places.flatMap((p, k) => (p === null ? [k] : [])));
  });
});

describe("a keyboard's keys", () => {
  it("show the signs that the phone types with them", () => {
    const boards = EVERY_KEY_FACE.flatMap((f) => (f.typing ? [{ names: f.names, typing: f.typing }] : []));
    expect(boards.length).toBeGreaterThan(0);
    for (const { names, typing } of boards) {
      for (const { key, alone, shift, third } of typing.keys) {
        const info = keyInfo(names[key] ?? "");
        // the space bar shows a bar, a letter its capital alone, and none its accents
        const letter = /^[a-z]$/.test(alone);
        const drawn = [info?.label, info?.signs?.shift, info?.signs?.chr];
        const printed = letter ? [shift, undefined, undefined] : [alone === " " ? "" : alone, shift, third?.[0]];
        expect(drawn, names[key]).toEqual(printed);
      }
    }
  });
});

describe("a key's place", () => {
  const at = (names: string[], places?: (KeyPlace | null)[]) =>
    keyPlaces({ names, kinds: names.map((n) => (n === "slide" ? "plug" : "press")), ...(places ? { places } : {}) });

  it("is under the rest of the keypad, three a row, where the list knows none for it: no key is left out", () => {
    const names = ["5", "camera", "music", "radio", "zoom", "slide"];
    expect(at(names)).toEqual([
      { on: "pad", row: 2, col: 1 },
      { on: "pad", row: 5, col: 0 },
      { on: "pad", row: 5, col: 1 },
      { on: "pad", row: 5, col: 2 },
      { on: "pad", row: 6, col: 0 },
      // a plug of no known place is the menu's, as the connectors are
      null,
    ]);
    // under a phone's own rows too
    expect(at(["fn", "camera"], [{ on: "pad", row: 7, col: 2 }, null])[1]).toEqual({ on: "pad", row: 8, col: 0 });
  });

  it("is its phone's where that gives one, a key usually there going to a row of its own", () => {
    const left: KeyPlace = { on: "beside", side: "left", half: "upper" };
    expect(at(["lsk", "clear"], [null, left])).toEqual([{ on: "pad", row: 5, col: 0 }, left]);
    // a key named twice: the first has the place
    expect(at(["5", "5"])).toEqual([
      { on: "pad", row: 2, col: 1 },
      { on: "pad", row: 5, col: 0 },
    ]);
    // two keys a phone gives one place: the first
    expect(at(["volup", "clear"], [left, left])).toEqual([left, { on: "pad", row: 5, col: 0 }]);
  });
});

describe("a tooltip", () => {
  it("names a key on an edge and the PC keys that press it, on the key's side", () => {
    expect(edgeTip("volup", ["PageUp"])).toBe("Volume up (PageUp)");
    expect(edgeTip("power", ["P", "F12"])).toBe("Power key (P, F12)");
    expect(edgeTip("voldown", [])).toBe("Volume down");
    expect(edgeTip("ptt", ["T"], { names: ["ptt"], titles: ["Talk key"] })).toBe("Talk key (T)");
    const side = (name: string) => tipSide(name, keyInfo(name)?.place);
    expect(["volup", "voldown", "ptt", "power"].map(side)).toEqual(["left", "left", "right", "top"]);
    expect(["5", "lsk", "up", "menu", "charger", "camera"].map(side)).toEqual([null, null, null, null, null, null]);
  });

  it("is none for a keyboard's key and one beside the display, which have their names on them", () => {
    expect(tipSide("kb-q", { on: "keyboard", row: 2, start: 8, width: 8, rows: 1 })).toBeNull();
    expect(tipSide("cba1", { on: "display", side: "right", slot: 0 })).toBeNull();
  });

  it("goes with the key wherever its phone has it", () => {
    expect(tipSide("power", { on: "beside", side: "right", half: "upper" })).toBe("top");
    expect(tipSide("camera", { on: "edge", side: "right", slot: 1 })).toBe("right");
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

describe("the power key", () => {
  it("is the key whose function it is, whatever its name", () => {
    expect(hasPowerKey(barFace(128, 128, [], ["power", "send"]))).toBe(true);
    const end = { ...barFace(128, 128, [], ["send", "end"]), functions: [[], ["power" as const]] };
    expect(hasPowerKey(end)).toBe(true);
    expect(hasPowerKey(barFace(128, 128, [], ["send", "end"]))).toBe(false);
  });

  it("switches the whole phone, its telephone or by a list, as the phone says", () => {
    const face = barFace(128, 128, [], ["power", "send"]);
    expect(powerKeyOf(face)).toBe("phone");
    const telephone = { ...face, power_key: "telephone" as const };
    expect(powerKeyOf(telephone)).toBe("telephone");
    const list = { ...face, power_key: "list" as const };
    expect(powerKeyOf(list)).toBe("list");
    // neither of which switches the phone off by itself
    expect([face, telephone, list].map(hasPowerKey)).toEqual([true, false, false]);
    expect(powerKeyOf(barFace(128, 128, [], ["send"]))).toBeNull();
  });
});
