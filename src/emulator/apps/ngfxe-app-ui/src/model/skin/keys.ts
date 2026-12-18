// SPDX-License-Identifier: MPL-2.0
// The boards' phone keys and how a person reads them (their one home): name, title, label, smaller label, and words in
// a sentence where the title does not give them. The digits' letters are the ITU E.161 ones every keypad of the period
// printed. A key a board names that is not here is itself: its name is its title and its label. A phone whose user
// guide calls a key in words of its own (its face's `titles`: a Navi key) is read by those.

import type { Face } from "../../core/types";

interface KeyInfo {
  /** The board's name for it. */
  name: string;
  /** For people (`Left soft key`). */
  title: string;
  /** Written on it (`5`, `Send`); empty for the soft keys and the navigation key's arms, which are drawn. */
  label: string;
  /** Its smaller label (`jkl`), if any. */
  sub?: string;
  /** Its name in a sentence where its title in lower case does not read as one (`volume up key`). */
  words?: string;
}

const ki = (name: string, title: string, label: string, sub?: string, words?: string): KeyInfo => ({
  name,
  title,
  label,
  ...(sub === undefined ? {} : { sub }),
  ...(words === undefined ? {} : { words }),
});

const KEY_INFO: readonly KeyInfo[] = [
  ki("1", "Key 1", "1", ""),
  ki("2", "Key 2", "2", "abc"),
  ki("3", "Key 3", "3", "def"),
  ki("4", "Key 4", "4", "ghi"),
  ki("5", "Key 5", "5", "jkl"),
  ki("6", "Key 6", "6", "mno"),
  ki("7", "Key 7", "7", "pqrs"),
  ki("8", "Key 8", "8", "tuv"),
  ki("9", "Key 9", "9", "wxyz"),
  ki("*", "Star key", "*", "+"),
  ki("0", "Key 0", "0", ""),
  ki("#", "Hash key", "#", ""),
  ki("lsk", "Left soft key", ""),
  ki("select", "Middle selection key", ""),
  ki("rsk", "Right soft key", ""),
  ki("up", "Navigation key: up", ""),
  ki("down", "Navigation key: down", ""),
  ki("left", "Navigation key: left", ""),
  ki("right", "Navigation key: right", ""),
  ki("clear", "Clear key", "C"),
  ki("send", "Call key", "Send"),
  ki("end", "End key", "End"),
  ki("volup", "Volume up", "+", undefined, "volume up key"),
  ki("voldown", "Volume down", "-", undefined, "volume down key"),
  ki("power", "Power key", "Power"),
  ki("ptt", "Push-to-talk key", "PTT"),
  ki("charger", "Charger", "Charger"),
  ki("headset", "Headset", "Headset"),
  ki("hook", "Headset button", "Headset button"),
  ki("simout", "SIM card", "SIM card"),
];

/** The phone a key is read on: its keys' names and the words its user guide has for them where they are the guide's
 *  own (a face's `names` and `titles`). */
export interface KeyFace {
  readonly names: readonly string[];
  readonly titles?: readonly (string | null)[] | undefined;
}

/** A key's facts, or undefined for a key this list does not know. */
export function keyInfo(name: string): KeyInfo | undefined {
  return KEY_INFO.find((k) => k.name === name);
}

/** The words `face`'s user guide has for its key `name` where they are the guide's own, else undefined. */
function guideTitle(name: string, face: KeyFace | undefined): string | undefined {
  if (face === undefined) return undefined;
  return face.titles?.[face.names.indexOf(name)] ?? undefined;
}

/** A key's name for people (`Left soft key`, `Charger`, `Key 5`), on `face` its guide's own where it has one (`Navi
 *  key`); an unknown name is itself. */
export function keyTitle(name: string, face?: KeyFace): string {
  return guideTitle(name, face) ?? keyInfo(name)?.title ?? name;
}

/** A key's name in a sentence: its own words, else its title in lower case but for an acronym (`charger`, `key 5`,
 *  `SIM card`), a colon's aside run on (`navigation key up`); on `face` its guide's own words where it has them, as
 *  the guide writes them in a sentence (`Navi key`). */
export function keyWords(name: string, face?: KeyFace): string {
  const own = guideTitle(name, face) ?? keyInfo(name)?.words;
  if (own !== undefined) return own;
  const title = keyTitle(name).replace(": ", " ");
  const first = title.split(" ")[0] ?? "";
  return /^[A-Z0-9-]{2,}$/.test(first) ? title : title.charAt(0).toLowerCase() + title.slice(1);
}

/**
 * A drawn key's accessible name: its title, led by the words written on it when the title does not hold them
 * (`2 abc, Key 2`, `Send, Green key (call, answer)`) — so a person who reads the key can say its name to a voice
 * control (WCAG 2.5.3, label in name); a key with only a sign on it (`*`, `+`) is its title. On `face`, the title is
 * its guide's own where it has one.
 */
export function keyName(name: string, face?: KeyFace): string {
  const info = keyInfo(name);
  const title = keyTitle(name, face);
  const written = [info?.label ?? "", info?.sub ?? ""].filter((w) => w !== "").join(" ");
  if (!/[0-9A-Za-z]/.test(written) || title.toLowerCase().includes(written.toLowerCase())) return title;
  return `${written}, ${title}`;
}

/**
 * Where a key comes in a list for people — the digits, the soft keys, the navigation key, send and end, the side keys,
 * the accessories — and after them any key this list does not know (rank 1000).
 */
export function keyRank(name: string): number {
  const i = KEY_INFO.findIndex((k) => k.name === name);
  return i < 0 ? 1000 : i;
}

/** Whether the phone has a key that switches it on and off: one of its own, or the End key of a phone without one (the
 *  Nokia 1600). */
export function hasPowerKey(face: Pick<Face, "functions">): boolean {
  return face.functions.some((of) => of.includes("power"));
}

/** The connectors, in the panel's order: the charger, a headset and its button, the SIM holder. */
export const CONNECTORS = ["charger", "headset", "hook", "simout"] as const;

/** The digit block's keys, row by row. */
export const DIGITS = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"] as const;

/** The navigation key's arms. */
export const NAV = ["up", "down", "left", "right"] as const;
