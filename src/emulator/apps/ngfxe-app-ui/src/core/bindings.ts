// SPDX-License-Identifier: MPL-2.0
// The key map as the app shows it, from the core's bindings (`KeyBindings`, the protocol's): the key map's words for
// the Keyboard map page and the editor, and the window's shortcuts as the menus show them, a row per command. The
// machine's core sends the bindings; the demo core uses the web's built-in ones.

import { SHORTCUT_NAMES, type KeyBindings } from "@ngfxe/core";

import type { KeymapInfo, ShortcutInfo } from "./types";

/** The key map's words from the core's bindings and the stored text. */
export function keymapInfo(b: KeyBindings, text: string | null): KeymapInfo {
  const bindings: Record<string, string[]> = {};
  for (const k of b.keys) (bindings[k.target] ??= []).push(k.text);
  const own = b.keys.flatMap((k) => (k.own === true ? [k.code] : []));
  return { path: b.source, text: text ?? "", errors: b.errors, notes: b.notes, bindings, own, bound: b.keys.length };
}

/** The window's shortcuts from the core's bindings, a row per command in the menus' order. */
export function shortcutsOf(b: KeyBindings): ShortcutInfo[] {
  return SHORTCUT_NAMES.map((command) => {
    const mine = b.shortcuts.filter((s) => s.command === command);
    return { command, keys: mine.map((s) => s.text), what: mine[0]?.what ?? command };
  });
}
