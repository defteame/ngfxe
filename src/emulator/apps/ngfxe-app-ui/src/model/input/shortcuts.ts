// SPDX-License-Identifier: MPL-2.0
// A window command's shortcut for people: its first key, as a keyboard writes it (`Ctrl+=`, not the key map's
// `Ctrl+Equals`: `../skin/keycaps.ts`'s `capOf`). A phone whose keyboard has a Ctrl key takes Ctrl for itself while a
// person reaches that key (`@ngfxe/core`'s `claimedByPhone`), so no shortcut with Ctrl is shown then.

import { MODS, modifierOf, reachedOn } from "@ngfxe/core";

import type { Face, KeymapInfo, PhoneStatus, ShortcutInfo, WindowCommand } from "../../core/types";
import { capOf } from "../skin/keycaps";

/** What says whose Ctrl is: the running phone, in its position now, and the key map. */
export interface KeysInUse {
  phone: { face: Pick<Face, "names" | "kinds" | "poses" | "typing">; status: Pick<PhoneStatus, "pose"> } | null;
  keymap: Pick<KeymapInfo, "bindings"> | null;
}

/** Whether Ctrl is the phone's now: the key map gives one of the computer's to the Ctrl key of the phone's keyboard, and
 *  a person reaches that key in the phone's position. */
export function phoneHasCtrl({ phone, keymap }: KeysInUse): boolean {
  const ctrl = phone?.face.typing?.ctrl;
  const name = ctrl === undefined ? undefined : phone?.face.names[ctrl];
  if (phone === null || name === undefined) return false;
  const pressedBy = keymap?.bindings[name] ?? [];
  return pressedBy.some((key) => modifierOf(key) === MODS.ctrl) && reachedOn(phone.face, phone.status.pose)(name);
}

/** The window's shortcuts to show: none with Ctrl while Ctrl is the phone's. */
export function shortcutsShown(shortcuts: readonly ShortcutInfo[], phoneCtrl: boolean): readonly ShortcutInfo[] {
  if (!phoneCtrl) return shortcuts;
  return shortcuts.map((s) => ({ ...s, keys: s.keys.filter((key) => !key.startsWith("Ctrl+")) }));
}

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
