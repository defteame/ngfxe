// SPDX-License-Identifier: MPL-2.0
// Typing on a phone's keyboard by the character the computer's key makes: the twin of ngfxe_app_model::typing, which
// says the rule, over the signs of the phone's keys in its face (`Face.typing`), held to it by the key tap's cases
// (tap-cases.json). The page asks it whether a key is the phone's (./keys.ts); which phone keys to press, the core works
// out by the same rule from the character it is sent.

import type { Face, Typing } from "./generated/protocol.ts";

/** What stands for a key that types an accent for the letter after it (`typing::ACCENT`; its `KeyboardEvent.key` is
 *  "Dead", which doesn't say which accent). */
export const ACCENT = "\u0301";

/** The phone's keyboard, while a person reaches it: what it types, and its keys' names by their index. */
export interface Keyboard {
  typing: Typing;
  names: readonly string[];
}

/** The keyboard of a phone in its position `pose`, or null: it has none, or its lid is closed. */
export function keyboardOn(face: Pick<Face, "names" | "poses" | "typing">, pose: number | undefined): Keyboard | null {
  const { typing } = face;
  const first = typing?.keys[0];
  if (typing === undefined || first === undefined) {
    return null;
  }
  const at = face.poses[pose ?? 0]?.keys;
  return at === undefined || at.includes(first.key) ? { typing, names: face.names } : null;
}

/** The character a key types, or undefined for a key that types none, and for one held with an Alt that isn't the
 *  layout's way to its character: AltGr, and on a Mac either Option key, but not with Control. */
export function characterOf(e: KeyboardEvent, mac: boolean): string | undefined {
  const made = mac ? !e.ctrlKey : e.getModifierState("AltGraph");
  if (e.altKey && !made) {
    return undefined;
  }
  if (e.key === "Dead") {
    return ACCENT;
  }
  // a layout's no-break spaces are spaces: a phone's keyboard has one
  return Array.from(e.key).length === 1 ? e.key.replace(/\p{Zs}/u, " ") : undefined;
}

/** The names that the number block's keys have beside their figures (`KeyboardEvent.key`, as `code` too). */
const ON_THE_BLOCK: ReadonlySet<string> = new Set([
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Insert",
  "Delete",
]);

/** The number block on a phone's keyboard: without NumLock its keys are the ones whose names they have, Home and the
 *  arrows, and a key's release goes where its press did. On a phone with number keys they stay its figures. */
export class NumberBlock {
  private readonly pressed = new Map<string, string>();

  /** The key an edge counts for; `keyboard`: a person reaches a phone's keyboard. */
  codeOf(e: KeyboardEvent, down: boolean, keyboard: boolean): string {
    const before = this.pressed.get(e.code);
    this.pressed.delete(e.code);
    if (!down) return before ?? e.code;
    if (!keyboard || !e.code.startsWith("Numpad") || !ON_THE_BLOCK.has(e.key)) return e.code;
    this.pressed.set(e.code, e.key);
    return e.key;
  }
}

/** Whether a key-down is the right Alt of a layout with AltGr on Windows, which presses a left Ctrl before it that no
 *  finger did: a phone that has both keys keeps the Alt's alone. */
export function bringsCtrl(e: KeyboardEvent, platform: string): boolean {
  return e.code === "AltRight" && e.key === "AltGraph" && /^win/i.test(platform);
}

/** Whether a phone's keyboard types a character. */
export function typesSign({ keys }: Typing, sign: string): boolean {
  return keys.some((k) => k.alone === sign || k.shift === sign || [k.third, k.both].some((s) => s?.includes(sign)));
}

/** The phone's modifiers a person holds (`typing::Holds`). */
export interface Holds {
  shift: boolean;
  ctrl: boolean;
  third: boolean;
}

/** What a sign stands for by itself, by its name (`stroke::by_sign`): on a phone's keyboard, held with `holds`, plus and
 *  minus zoom with its Ctrl; on number keys (null) the key with the sign, and `+` the plus sign. */
export function strokeOfSign(sign: string, holds: Holds | null): string | undefined {
  if (holds === null) {
    return sign === "+" ? "plus" : /^[0-9*#]$/.test(sign) ? sign : undefined;
  }
  if (!holds.ctrl) {
    return undefined;
  }
  return sign === "-" ? "kb-zoom-out" : sign === "+" || sign === "=" ? "kb-zoom-in" : undefined;
}

/** Whether a character is a letter of another alphabet than the Latin one (`typing::of_another_alphabet`). */
const ofAnotherAlphabet = (sign: string): boolean => /^(?=\p{Alphabetic})[^\0-\u036f\u1e00-\u1eff]$/u.test(sign);

/** Whether a key held with a Mac's Command key is the phone's, as if with its Ctrl (`typing::with_command`): the letters
 *  that a Mac's own programs take so in a text, by the sign or, for a letter of another alphabet, by its place, and plus
 *  and minus, which zoom. */
export function withCommand(sign: string, code: string): boolean {
  return /^[acvxz+=-]$/i.test(ofAnotherAlphabet(sign) ? code.replace("Key", "") : sign);
}

/** What a character presses on the phone (`typing::Typing::aim`): a key, with what is typed in the stead of another
 *  alphabet's letter (`instead`), or nothing. `place`: the phone key the key map gives the computer's. */
export function aimOf(typing: Typing, sign: string, place: number | null, holds: Holds): { instead?: string } | null {
  const key = {};
  if (typesSign(typing, sign)) {
    return key;
  }
  const own = typing.keys.find((k) => k.key === place);
  if (((holds.ctrl || holds.third) && /^[A-Za-z0-9]$/.test(sign)) || own === undefined) {
    return null;
  }
  if (holds.third) {
    // the phone's own third sign there; with Shift that with both, or the one over a figure or a sign
    const over = own.both === undefined && !/\p{Alphabetic}/u.test(own.alone) ? own.shift : own.both;
    return (holds.shift ? over : own.third) === undefined ? null : key;
  }
  if (sign === ACCENT) {
    return own.alone === "'" ? key : null;
  }
  if (!ofAnotherAlphabet(sign)) {
    return null;
  }
  return holds.ctrl ? key : { instead: (/\p{Uppercase}/u.test(sign) ? own.shift : undefined) ?? own.alone };
}
