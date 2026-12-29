// SPDX-License-Identifier: MPL-2.0
// The built-in key map in a page (`WEB_DEFAULT_KEYS`, written from the core's own), held to every phone's keys: each
// has a PC key but the power key and the plugs, which the menus have, a PC key does one thing, and no letter presses a
// key by itself on a phone without a keyboard. A keyboard's lines (`[keys.keyboard]`) are held apart from the others:
// they count while a person reaches its keys.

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
      // of a phone that opens and closes, the keys each position reaches
      return (f.poses ?? [undefined]).flatMap((pose, i) => {
        const reached = reachedOn({ ...f, poses: f.poses ?? [] }, i);
        const pressed = new Set(b.keys.map((k) => targetOf(b, k.code, k.mods, reached)));
        const asked = f.names.filter((n, k) => reached(n) && n !== "power" && f.kinds[k] !== "plug");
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

  it("presses the keys that only some phones have with Alt, and Menu with F10 and the computer's own", () => {
    const some = ["menu", "edit", "ptt", "voice", "app1", "app2", "hook", "clear"].map(bound);
    expect(some[0]).toEqual(["Alt+M", "F10", "ContextMenu"]);
    expect(some.slice(1).flat()).toEqual(["Alt+E", "Alt+T", "Alt+V", "Alt+A", "Alt+B", "Alt+K", "Delete"]);
  });

  it("leaves the power key and the plugs to the menus, and no letter by itself presses a telephone's key", () => {
    expect(["power", "charger", "headset", "usb", "simout"].flatMap(bound)).toEqual([]);
    expect(keypad.filter((k) => k.code.startsWith("Key") && k.mods === 0)).toEqual([]);
  });

  it("gives a PC key one thing to do: no phone key's is another's, a shortcut's or the page's own", () => {
    const chord = (k: { code: string; mods: number }) => `${k.mods}+${k.code}`;
    for (const phone of [keypad, keyboard]) {
      const all = [...phone, ...shortcuts].map(chord);
      expect(all.filter((c, i) => all.indexOf(c) !== i)).toEqual([]);
    }
    // the page's own keys are all held with Ctrl or the Command key, the phone's with nothing, with Alt or, to mark and
    // copy text, with Shift
    expect(PAGE_KEYS.every((k) => k.mod === true)).toBe(true);
    expect(keys.filter((k) => ![0, MODS.alt, MODS.shift].includes(k.mods))).toEqual([]);
    const shifted = keys.filter((k) => k.mods === MODS.shift).map((k) => [k.code, k.target]);
    expect(shifted).toEqual([
      ...["Up", "Down", "Left", "Right"].map((d) => [`Arrow${d}`, `mark-${d.toLowerCase()}`]),
      ["F1", "copy"],
      ["F2", "paste"],
    ]);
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
    expect(["kb-esc", "kb-caps"].map(bound)).toEqual([["Escape"], ["Alt+C"]]);
  });
});
