// SPDX-License-Identifier: MPL-2.0
// The built-in key map in a page (`WEB_DEFAULT_KEYS`, written from the core's own), held to every phone's keys: each
// has a PC key, a PC key does one thing, and the letters leave the page's own keys and a phone's figures alone.

import { WEB_DEFAULT_KEYS } from "@ngfxe/core";
import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { PAGE_KEYS } from "../../app/paletteCommands";
import { KEYS } from "../skin/keys";

const { keys, shortcuts } = WEB_DEFAULT_KEYS;
const bound = (target: string) => keys.filter((k) => k.target === target).map((k) => k.text);

describe("the built-in key map", () => {
  it("has a PC key for every key of every phone", () => {
    const without = KEY_FACES.flatMap((f) =>
      f.names.filter((n) => bound(n).length === 0).map((n) => `${f.title}: ${n}`),
    );
    expect(without).toEqual([]);
    // and for none the page's list of keys does not know
    const known = new Set(KEYS.map((k) => k.name));
    expect(keys.filter((k) => !known.has(k.target))).toEqual([]);
  });

  it("presses the Menu, Edit, C and push-to-talk keys with a key each", () => {
    expect(["menu", "edit", "clear", "ptt"].map(bound)).toEqual([["M"], ["E"], ["Delete"], ["T"]]);
  });

  it("gives a PC key one thing to do: no phone key's is another's, a shortcut's or the page's own", () => {
    const chord = (k: { code: string; mods: number }) => `${k.mods}+${k.code}`;
    const all = [...keys, ...shortcuts].map(chord);
    expect(all.filter((c, i) => all.indexOf(c) !== i)).toEqual([]);
    // the page's own keys are all held with Ctrl or the Command key, the phone's with nothing
    expect(PAGE_KEYS.every((k) => k.mod === true)).toBe(true);
    expect(keys.filter((k) => k.mods !== 0)).toEqual([]);
  });

  it("types a figure with its own key and the numeric keypad's, and with no letter", () => {
    for (const d of "0123456789") expect(bound(d)).toEqual([d, `Numpad${d}`]);
  });
});
