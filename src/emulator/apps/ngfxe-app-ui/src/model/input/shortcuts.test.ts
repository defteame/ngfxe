// SPDX-License-Identifier: MPL-2.0
// A window command's shortcut, for people: its first key on a menu's item, and the hint line's words.

import { describe, expect, it } from "vitest";

import type { ShortcutInfo } from "../../core/types";
import { keyOf, shortcutOf } from "./shortcuts";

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
