// SPDX-License-Identifier: MPL-2.0
// A window command's shortcut for people: its first key, as a keyboard writes it (`Ctrl+=`, not the key map's
// `Ctrl+Equals`: `../skin/keycaps.ts`'s `capOf`).

import type { ShortcutInfo, WindowCommand } from "../../core/types";
import { capOf } from "../skin/keycaps";

/** A command's first shortcut (a menu item shows it), or none. */
export function shortcutOf(shortcuts: readonly ShortcutInfo[], c: WindowCommand | undefined): string | undefined {
  if (c === undefined) return undefined;
  const key = shortcuts.find((s) => s.command === c)?.keys[0];
  return key === undefined ? undefined : capOf(key).text;
}

/** A command's first shortcut, or `the menu` (the hint line's words). */
export function keyOf(shortcuts: readonly ShortcutInfo[], c: WindowCommand): string {
  return shortcutOf(shortcuts, c) ?? "the menu";
}
