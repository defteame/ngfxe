// SPDX-License-Identifier: MPL-2.0
// What the app says of a key that doesn't type on the phone what it types on the computer: nothing on the phone shows
// why. A sign that is missing in the text is said every time, but not at every key of a word in a row; what holds for
// the phone as a whole is said once in an opened page.

import type { Face, KeyVerdict } from "../../core/types";
import { keyboardInside, OPEN_TO_TYPE } from "../skin/inside";
import { capOf } from "../skin/keycaps";
import { hasTypingKeys } from "../skin/keys";

/** A line of the app's about a key; `once`: it is said once in an opened page. */
export interface KeyHint {
  readonly text: string;
  readonly once: boolean;
}

/** The least between two lines that are said every time, ms. */
export const HINT_APART_MS = 10_000;

/** The computer's key that presses the key `name` of the phone, as a sentence names it ("right Alt"). */
function pressedWith(name: string | undefined, bindings: Record<string, string[]> | undefined): string | undefined {
  const key = name === undefined ? undefined : bindings?.[name]?.[0];
  return key === undefined ? undefined : capOf(key).text.replace(/^Right /, "right ");
}

/** What is said of a character that the phone lacks (`KeyVerdict.lacks`), by where its text is written: with the keys of
 *  its keyboard, whose own table of signs has more of them and opens with its key for the third signs tapped alone; with
 *  number keys, also those on the cover of a keyboard; on its display. A letter of another alphabet types what the
 *  keyboard's key there does. */
export function hintOfLacks(
  { lacks, instead }: Pick<KeyVerdict, "lacks" | "instead">,
  phone: { face: Pick<Face, "names" | "poses" | "typing" | "displays">; pose?: number | undefined },
  bindings: Record<string, string[]> | undefined,
): KeyHint | null {
  if (lacks === undefined) return null;
  if (instead !== undefined) return { text: "This phone's keyboard has Latin letters only", once: true };
  const { names, typing, displays } = phone.face;
  const letter = /^\p{L}$/u.test(lacks);
  const inside = keyboardInside(phone);
  if (letter && inside) return { text: OPEN_TO_TYPE, once: false };
  if (typing !== undefined && !inside) {
    const third = pressedWith(names[typing.third], bindings);
    const table = third === undefined ? "" : `. Its own table of signs: ${third}`;
    return { text: `Not on this phone's keyboard${table}`, once: false };
  }
  if (!hasTypingKeys({ names }) && displays.some((d) => d.touch === true)) {
    return { text: "This phone has no letter keys: write on its display", once: true };
  }
  return letter
    ? { text: "This phone has no letter keys: write with its number keys", once: true }
    : { text: "Not on this phone's keys", once: false };
}

/** Says hints as often as each is to be said. */
export function hinter(say: (text: string) => void): (hint: KeyHint | null) => void {
  const told = new Set<string>();
  let last = -Infinity;
  return (hint) => {
    if (hint === null) return;
    const now = Date.now();
    if (hint.once ? told.has(hint.text) : now - last < HINT_APART_MS) return;
    if (hint.once) told.add(hint.text);
    else last = now;
    say(hint.text);
  };
}
