// SPDX-License-Identifier: MPL-2.0
// A window command's shortcut for people: its first key, as a keyboard writes it (`Ctrl+=`, not the key map's
// `Ctrl+Equals`; on a Mac `⌘=`: `../skin/keycaps.ts`'s `shortcutCap`). A phone whose keyboard has a Ctrl key takes Ctrl
// for itself while a person reaches that key (`@ngfxe/core`'s `claimedByPhone`), and a phone with letter keys takes the
// letters, with Alt and Shift too: no shortcut of theirs is shown then.

import { keyboardOn, MODS, modifierOf, onMac, reachedOn } from "@ngfxe/core";

import type { Face, KeymapInfo, PhoneStatus, ShortcutInfo, WindowCommand } from "../../core/types";
import { MAC_ALT, shortcutCap } from "../skin/keycaps";
import { boardKey } from "../skin/keys";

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

/** Whether the letters are the phone's now: a person reaches the keyboard it has. */
export function phoneHasLetters({ phone }: Pick<KeysInUse, "phone">): boolean {
  return phone !== null && keyboardOn(phone.face, phone.status.pose) !== null;
}

/** What the phone has of the computer's keyboard now. */
export interface PhonesKeys {
  ctrl: boolean;
  letters: boolean;
}

export const phonesKeys = (s: KeysInUse): PhonesKeys => ({ ctrl: phoneHasCtrl(s), letters: phoneHasLetters(s) });

/** The window's shortcuts to show: none with Ctrl while Ctrl is the phone's, none with Alt, Shift and a letter while the
 *  letters are. */
export function shortcutsShown(shortcuts: readonly ShortcutInfo[], phones: PhonesKeys): readonly ShortcutInfo[] {
  const { ctrl, letters } = phones;
  if (!ctrl && !letters) return shortcuts;
  const taken = (key: string) => (ctrl && key.startsWith("Ctrl+")) || (letters && /^Alt\+Shift\+[A-Z]$/.test(key));
  return shortcuts.map((s) => ({ ...s, keys: s.keys.filter((key) => !taken(key)) }));
}

/** What browsers never give a page in a tab: a new window, a new tab, and this one closed. A Mac's are Command's, with
 *  letters that are not the phone's. */
const BROWSERS = ["Ctrl+N", "Ctrl+T", "Ctrl+W"];

/** Who goes before the phone at keys it would have, a sentence each: the browser, for a page in a tab (`inTab`); on a
 *  Mac the programs that arrange windows, whose keys are the joystick's. */
export function takenBefore(face: Pick<Face, "names">, phones: PhonesKeys, inTab: boolean): string[] {
  const mac = onMac();
  const [first, ...rest] = BROWSERS.map((k) => shortcutCap(k).text);
  return [
    ...(phones.ctrl && inTab && !mac
      ? [`In a tab the browser keeps ${first ?? ""}, ${rest.join(" and ")} for itself.`]
      : []),
    ...(phones.letters && mac && face.names.includes(boardKey("stick"))
      ? [`A program that arranges windows may take ${MAC_ALT} with an arrow or Enter first. Edit… sets other keys.`]
      : []),
  ];
}

/** A command's first shortcut (a menu item shows it), or none. */
export function shortcutOf(shortcuts: readonly ShortcutInfo[], c: WindowCommand | undefined): string | undefined {
  if (c === undefined) return undefined;
  const key = shortcuts.find((s) => s.command === c)?.keys[0];
  if (key === undefined) return undefined;
  const cap = shortcutCap(key);
  return onMac() ? cap.text : cap.parts.join("+");
}

/** A command's first shortcut, or `the menu` (the hint line's words). */
export function keyOf(shortcuts: readonly ShortcutInfo[], c: WindowCommand): string {
  return shortcutOf(shortcuts, c) ?? "the menu";
}
