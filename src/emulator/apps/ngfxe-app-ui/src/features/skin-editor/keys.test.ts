// SPDX-License-Identifier: MPL-2.0
// How the editor reads a key: a letter by its key on a Latin layout and by its place on another, AltGr not taken for
// Ctrl, the canvas's own keys apart, a tool's letter held with Ctrl said, and a double click's reach.

import { describe, expect, it } from "vitest";

import {
  canvasScoped,
  COMMAND_LETTERS,
  ctrlHeldWords,
  DOUBLE_PX,
  keyOf,
  letterOf,
  modHeld,
  type KeyLike,
} from "./keys";
import { inTree, treeKey } from "./useCanvasKeys";

const key = (k: string, code: string, mods: Partial<KeyLike> = {}, altGr = false): KeyLike => ({
  key: k,
  code,
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  getModifierState: (m: string) => altGr && m === "AltGraph",
  ...mods,
});

describe("the editor's keys", () => {
  it("read a letter by its key on a Latin layout, by its place on another, and nothing else as a letter", () => {
    expect(letterOf(key("p", "KeyP"))).toBe("p");
    expect(letterOf(key("P", "KeyP", { shiftKey: true }))).toBe("p");
    // a French layout's A where a US keyboard has its Q: the letter typed, not the place
    expect(letterOf(key("a", "KeyQ"))).toBe("a");
    // a Cyrillic layout: з on the P key is P, ф on the A key is A
    expect(letterOf(key("з", "KeyP"))).toBe("p");
    expect(letterOf(key("ф", "KeyA"))).toBe("a");
    expect(letterOf(key("[", "BracketLeft"))).toBeNull();
    expect(letterOf(key("Delete", "Delete"))).toBeNull();
    expect(letterOf(key("2", "Digit2"))).toBeNull();
    // the tools take a letter of another script as its Latin letter, its case by Shift; other keys as they are
    expect(keyOf(key("ф", "KeyA"))).toBe("a");
    expect(keyOf(key("Ф", "KeyA", { shiftKey: true }))).toBe("A");
    expect(keyOf(key("Delete", "Delete"))).toBe("Delete");
    expect(keyOf(key("]", "BracketRight"))).toBe("]");
  });

  it("take Ctrl and ⌘ for a command, but not AltGr typing a symbol", () => {
    expect(modHeld(key("z", "KeyZ", { ctrlKey: true }))).toBe(true);
    expect(modHeld(key("z", "KeyZ", { metaKey: true }))).toBe(true);
    expect(modHeld(key("z", "KeyZ"))).toBe(false);
    // AltGr+Q on a German layout types @: Windows says Ctrl and Alt
    expect(modHeld(key("@", "KeyQ", { ctrlKey: true, altKey: true }, true))).toBe(false);
    // Ctrl+Alt held by hand, no symbol typed: Ctrl still
    expect(modHeld(key("ArrowLeft", "ArrowLeft", { ctrlKey: true, altKey: true }))).toBe(true);
  });

  it("keep the arrows, Tab, Enter, Space and the page keys the canvas's alone", () => {
    for (const k of ["ArrowLeft", "ArrowDown", "Tab", "Enter", " ", "PageUp", "PageDown"])
      expect(canvasScoped(k), k).toBe(true);
    for (const k of ["Escape", "Delete", "Backspace", "p", "M", "[", "+", "0", "F8", ".", ","])
      expect(canvasScoped(k), k).toBe(false);
  });

  it("say what a tool's letter held with Ctrl would have done, and leave the commands' letters alone", () => {
    expect(ctrlHeldWords("p", "Pen")).toMatch(/^Release (Ctrl|⌘) to use the Pen \(P\)$/);
    for (const l of ["z", "y", "s", "a", "d", "c", "x", "v"]) expect(COMMAND_LETTERS.has(l), l).toBe(true);
    for (const l of ["p", "r", "u", "e", "h"]) expect(COMMAND_LETTERS.has(l), l).toBe(false);
  });

  it("count two presses a double click as far apart as the pointer is coarse", () => {
    expect(DOUBLE_PX).toEqual({ mouse: 6, pen: 12, touch: 24 });
    // a finger's second tap is reached past its slop
    expect(DOUBLE_PX.touch).toBeGreaterThan(8);
  });
});

describe("the structure's trees' keys", () => {
  it("are the walk, Enter and Space, F2, Delete, Ctrl+D, Alt with the arrows and the row's menu; a tool's letter is not", () => {
    const k = (key: string, over: Partial<KeyboardEvent> = {}) =>
      treeKey({ key, shiftKey: false, altKey: false, ctrlKey: false, metaKey: false, ...over });
    for (const key of ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "Enter", " ", "F2", "Delete"])
      expect(k(key)).toBe(true);
    expect([k("ArrowUp", { altKey: true }), k("d", { ctrlKey: true }), k("d", { metaKey: true })]).toEqual([
      true,
      true,
      true,
    ]);
    expect([k("F10", { shiftKey: true }), k("ContextMenu")]).toEqual([true, true]);
    expect([k("a"), k("v"), k("d"), k("Escape"), k("z", { ctrlKey: true }), k("F10")]).toEqual([
      false,
      false,
      false,
      false,
      false,
      false,
    ]);
    const tree = document.createElement("div");
    tree.setAttribute("role", "tree");
    const row = document.createElement("div");
    tree.appendChild(row);
    expect([inTree(row), inTree(tree), inTree(document.body)]).toEqual([true, true, false]);
  });
});
