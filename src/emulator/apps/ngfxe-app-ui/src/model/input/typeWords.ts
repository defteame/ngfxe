// SPDX-License-Identifier: MPL-2.0
// What a person is told who first reaches a phone's keyboard on a computer: that their own types on it, and which of
// its keys the unnamed buttons beside the phone's display are.

import type { Face } from "../../core/types";
import { bestCap } from "../skin/keycaps";

export interface TypeWords {
  type: string;
  /** Which keys the buttons beside the display are; null for a phone with none, or where one of them has no key. */
  buttons: string | null;
}

/** The words for `face` with the key map's `bindings`. */
export function typeWords(face: Pick<Face, "names">, bindings: Readonly<Record<string, string[]>>): TypeWords {
  const caps = face.names.filter((n) => /^cba\d$/.test(n)).map((n) => bestCap(bindings[n] ?? [])?.text);
  const [first, last] = [caps[0], caps.at(-1)];
  const unnamed = caps.length < 2 || first === undefined || last === undefined || caps.includes(undefined);
  return {
    type: "Type on your keyboard.",
    buttons: unnamed ? null : `${first} to ${last} are the buttons beside the display.`,
  };
}
