// SPDX-License-Identifier: MPL-2.0
// Key bindings by host: Ctrl+O, Ctrl+E, Ctrl+W, Ctrl+1/2/3, Ctrl+K and the tree's arrows. A browser keeps Ctrl+W from
// the page, so *Close* is Alt+Shift+X there. The tree takes keys only while no text field, menu or dialog has the
// keyboard (the emulator app's model/input/keyRoute.ts rule).

import type { NavKey } from "@ngfxe/fw-studio-client";

/** What a key asks for. */
type KeyAction =
  | { kind: "open" }
  | { kind: "export" }
  | { kind: "close" }
  | { kind: "tab"; tab: "details" | "hex" | "die" }
  | { kind: "palette" }
  | { kind: "nav"; key: NavKey };

/** What the keys need of the event. */
export interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** The elements that keep their keys: a text field, a menu, a dialog, a list box. */
export const OWNS_KEYS =
  'input, textarea, select, [contenteditable="true"], [role="menu"], [role="dialog"], [role="alertdialog"], [role="listbox"], [role="grid"]';

const NAV: Record<string, NavKey> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  Enter: "enter",
  Home: "home",
  End: "end",
  PageUp: "page_up",
  PageDown: "page_down",
};

/** The action of a key: `desktop` when the page has Ctrl+W, `owned` when a field has the keyboard. */
export function keyAction(e: KeyLike, desktop: boolean, owned: boolean): KeyAction | null {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.altKey && !e.shiftKey) {
    switch (e.code) {
      case "KeyO":
        return { kind: "open" };
      case "KeyE":
        return { kind: "export" };
      case "KeyK":
        return { kind: "palette" };
      case "KeyW":
        return desktop ? { kind: "close" } : null;
      case "Digit1":
        return { kind: "tab", tab: "details" };
      case "Digit2":
        return { kind: "tab", tab: "hex" };
      case "Digit3":
        return { kind: "tab", tab: "die" };
      default:
        return null;
    }
  }
  if (e.altKey && e.shiftKey && !mod && e.code === "KeyX") return { kind: "close" };
  if (mod || e.altKey || owned) return null;
  const nav = NAV[e.key];
  return nav ? { kind: "nav", key: nav } : null;
}

/** The keys' names as menus show them, by host. */
export function shortcutText(
  action: "open" | "export" | "close" | "details" | "hex" | "die" | "palette",
  desktop: boolean,
): string {
  switch (action) {
    case "open":
      return "Ctrl+O";
    case "export":
      return "Ctrl+E";
    case "close":
      return desktop ? "Ctrl+W" : "Alt+Shift+X";
    case "details":
      return "Ctrl+1";
    case "hex":
      return "Ctrl+2";
    case "die":
      return "Ctrl+3";
    case "palette":
      return "Ctrl+K";
  }
}
