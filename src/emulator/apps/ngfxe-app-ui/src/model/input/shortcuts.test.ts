// SPDX-License-Identifier: MPL-2.0
// A window command's shortcut, for people: its first key on a menu's item, and the hint line's words; none with Ctrl
// while Ctrl is the phone's.

import { describe, expect, it } from "vitest";

import type { ShortcutInfo } from "../../core/types";
import { type KeysInUse, keyOf, phoneHasCtrl, shortcutOf, shortcutsShown } from "./shortcuts";

const SHORTCUTS = [
  { command: "pause", keys: ["Ctrl+P", "F9"] },
  { command: "zoom-in", keys: ["Ctrl+Equals"] },
  { command: "zoom-out", keys: ["Ctrl+Minus"] },
] as unknown as ShortcutInfo[];

describe("a command's shortcut", () => {
  it("is its first key, none where it has none or there is no command", () => {
    expect(shortcutOf(SHORTCUTS, "pause")).toBe("Ctrl+P");
    expect(shortcutOf(SHORTCUTS, "screenshot")).toBeUndefined();
    expect(shortcutOf(SHORTCUTS, undefined)).toBeUndefined();
  });

  it("is said as a keyboard writes it, its modifiers kept", () => {
    expect(shortcutOf(SHORTCUTS, "zoom-in")).toBe("Ctrl+=");
    expect(shortcutOf(SHORTCUTS, "zoom-out")).toBe("Ctrl+-");
  });

  it("is said as the menu where it has no key, on the hint line", () => {
    expect(keyOf(SHORTCUTS, "pause")).toBe("Ctrl+P");
    expect(keyOf(SHORTCUTS, "screenshot")).toBe("the menu");
  });
});

describe("Ctrl", () => {
  const pose = (id: string, keys: number[]) => ({
    id,
    title: id,
    sensed: true,
    hold: "upright" as const,
    displays: [],
    keys,
    next: [],
  });
  const NAMES = ["5", "kb-ctrl"];
  const TYPING = { shift: [], third: -1, third_apart_ms: 0, ctrl: 1, keys: [] };
  const POSES = [pose("open", [1]), pose("closed", [0])];
  const inUse = (at: number | undefined, by: string[] = ["ControlLeft"], names = NAMES, poses = POSES): KeysInUse => ({
    phone: {
      face: { names, kinds: names.map(() => "press"), poses, ...(names.includes("kb-ctrl") && { typing: TYPING }) },
      status: at === undefined ? {} : { pose: at },
    },
    keymap: { bindings: { "kb-ctrl": by } },
  });

  it("is the phone's while a person reaches the Ctrl of its keyboard, and the key map gives it one of theirs", () => {
    expect([undefined, 0, 1].map((at) => phoneHasCtrl(inUse(at)))).toEqual([true, true, false]);
    expect(phoneHasCtrl(inUse(0, ["CapsLock"]))).toBe(false);
    expect(phoneHasCtrl(inUse(0, ["CapsLock", "ControlRight"]))).toBe(true);
    // a phone without the key, no phone, no map yet
    expect(phoneHasCtrl(inUse(undefined, ["ControlLeft"], ["5"], []))).toBe(false);
    expect(phoneHasCtrl({ ...inUse(0), phone: null })).toBe(false);
    expect(phoneHasCtrl({ ...inUse(0), keymap: null })).toBe(false);
  });

  it("is in no shortcut shown while it is the phone's: a command shows its next key, or none", () => {
    expect(shortcutsShown(SHORTCUTS, false)).toBe(SHORTCUTS);
    const shown = shortcutsShown(SHORTCUTS, true);
    expect(shown.map((s) => s.keys)).toEqual([["F9"], [], []]);
    expect([shortcutOf(shown, "pause"), shortcutOf(shown, "zoom-in")]).toEqual(["F9", undefined]);
  });
});
