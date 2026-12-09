// SPDX-License-Identifier: MPL-2.0
// Key bindings by host: Ctrl+O, Ctrl+E, Ctrl+W, Ctrl+1 to Ctrl+6 (the views in their strip's order), Ctrl+K and the tree's
// arrows. A browser keeps Ctrl+W from the page, so *Close* is Alt+Shift+X there. The tree takes keys only while no text
// field, menu or dialog has the keyboard (the emulator app's model/input/keyRoute.ts rule).

import type { NavKey } from "@ngfxe/fw-studio-client";

import { TABS, type Tab } from "./tabs";

/** What a key asks for. */
type KeyAction =
  | { kind: "open" }
  | { kind: "export" }
  | { kind: "close" }
  | { kind: "tab"; tab: Tab }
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
    const tab = TABS.find((_, i) => e.code === `Digit${i + 1}`);
    if (tab) return { kind: "tab", tab };
    switch (e.code) {
      case "KeyO":
        return { kind: "open" };
      case "KeyE":
        return { kind: "export" };
      case "KeyK":
        return { kind: "palette" };
      case "KeyW":
        return desktop ? { kind: "close" } : null;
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
export function shortcutText(action: "open" | "export" | "close" | "palette" | Tab, desktop: boolean): string {
  switch (action) {
    case "open":
      return "Ctrl+O";
    case "export":
      return "Ctrl+E";
    case "close":
      return desktop ? "Ctrl+W" : "Alt+Shift+X";
    case "palette":
      return "Ctrl+K";
    default:
      return `Ctrl+${TABS.indexOf(action) + 1}`;
  }
}
