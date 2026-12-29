// SPDX-License-Identifier: MPL-2.0
// The built-in key map in a page (`WEB_DEFAULT_KEYS`, written from the core's own), held to every phone's keys: each
// has a PC key, a PC key does one thing, and the letters leave the page's own keys and a phone's figures alone. A
// keyboard's lines (`[keys.keyboard]`) are held apart from the others: they count while a person reaches its keys.

import { MODS, WEB_DEFAULT_KEYS, reachedOn, targetOf } from "@ngfxe/core";
import { EVERY_KEY_FACE, boundOn } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { PAGE_KEYS } from "../../app/paletteCommands";
import { KEYS } from "../skin/keys";

const { keys, shortcuts } = WEB_DEFAULT_KEYS;
const keyboard = keys.filter((k) => k.keyboard === true);
const keypad = keys.filter((k) => k.keyboard !== true);
const bound = (target: string) => keys.filter((k) => k.target === target).map((k) => k.text);
// a phone without soft keys goes back with its Back key: the core reads the right soft key's lines for it (`STAND_INS`)
const standsIn = (name: string, names: readonly string[]) =>
  name === "back" && !names.includes("rsk") && keys.some((k) => k.target === "rsk");

describe("the built-in key map", () => {
  it("has a PC key for every key of every phone", () => {
    const without = EVERY_KEY_FACE.flatMap((f) => {
      const b = boundOn(WEB_DEFAULT_KEYS, f);
      // of a phone that opens and closes, the keys each position reaches; its plugs, which the menu has too, where the
      // keyboard's lines leave them their letters
      return (f.poses ?? [undefined]).flatMap((pose, i) => {
        const reached = reachedOn({ ...f, poses: f.poses ?? [] }, i);
        const pressed = new Set(b.keys.map((k) => targetOf(b, k.code, k.mods, reached)));
        const asked = f.names.filter((n, k) => reached(n) && !(pose !== undefined && f.kinds[k] === "plug"));
        const lacks = asked.filter((n) => !pressed.has(n) && !standsIn(n, f.names));
        return lacks.map((n) => `${f.title} ${pose?.id ?? ""}: ${n}`);
      });
    });
    expect(without).toEqual([]);
    // and for none the page's list of keys does not know, nor a phone that does it with several
    const known = new Set([
      ...KEYS.map((k) => k.name),
      ...EVERY_KEY_FACE.flatMap((f) => (f.strokes ?? []).map((s) => s.name)),
    ]);
    expect(keys.filter((k) => !known.has(k.target))).toEqual([]);
  });

  it("presses the Menu, Edit, C and push-to-talk keys with a key each", () => {
    expect(["menu", "edit", "clear", "ptt"].map(bound)).toEqual([["M"], ["E"], ["Delete"], ["T"]]);
  });

  it("gives a PC key one thing to do: no phone key's is another's, a shortcut's or the page's own", () => {
    const chord = (k: { code: string; mods: number }) => `${k.mods}+${k.code}`;
    for (const phone of [keypad, keyboard]) {
      const all = [...phone, ...shortcuts].map(chord);
      expect(all.filter((c, i) => all.indexOf(c) !== i)).toEqual([]);
    }
    // the page's own keys are all held with Ctrl or the Command key, the phone's with nothing, and a keyboard's joystick
    // and program buttons with Alt
    expect(PAGE_KEYS.every((k) => k.mod === true)).toBe(true);
    expect(keypad.filter((k) => k.mods !== 0)).toEqual([]);
    expect(keyboard.filter((k) => k.mods !== 0 && k.mods !== MODS.alt)).toEqual([]);
  });

  it("types a figure with its own key and the numeric keypad's, and with no letter", () => {
    for (const d of "0123456789") {
      expect(bound(d)).toEqual([d, `Numpad${d}`]);
      expect(bound(`kb-${d}`)).toEqual([d, `Numpad${d}`]);
    }
  });

  it("types a letter with its own key", () => {
    for (const c of "ABCDEFGHIJKLMNOPQRSTUVWXYZ") expect(bound(`kb-${c.toLowerCase()}`)).toEqual([c]);
  });

  it("presses a keyboard's Esc with Escape and its Caps with no key that changes what the computer types", () => {
    expect(["kb-esc", "kb-caps"].map(bound)).toEqual([["Escape", "Backquote"], ["Alt+C"]]);
  });
});
