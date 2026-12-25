// SPDX-License-Identifier: MPL-2.0
// The phones' keys, the one list of them (`KEYS`): what a key is called, where it usually is on a phone, what is
// printed on it, and what the lists call it. Nothing else in the page asks for a key by name to lay it out or draw it:
// a new kind of key is a row here (and a line in the built-in `keymap.ini`), and a new phone with known keys is none.
//
// A phone whose key is somewhere else gives its place (its face's `places`: the Nokia 2300's power key, on its front),
// and one whose user guide calls a key in words of its own gives those (`titles`: a Navi key). A key a board names that
// is not in the list is itself: its name is its title and what is printed on it, and it stands under the digits
// (`keyPlaces`), so a phone's every key is on the drawn phone.
//
// The digits' letters are the ITU E.161 ones every keypad of the period printed.

import type { Face, KeyPlace } from "../../core/types";

export type { KeyPlace };

/** A sign drawn on a key: a bar, an arrow, the handset lifted and in its cradle (`./handset.ts`), and the line drawings
 *  of `./marks.ts`. */
export type Mark = "bar" | Arrow | "call" | "end" | LineMark;

/** The way an arrow points. */
export type Arrow = "up" | "right" | "down" | "left";

/** A sign drawn in lines (`./marks.ts`). */
export type LineMark = "menu" | "edit" | "power";

interface KeyInfo {
  /** The board's name for it. */
  name: string;
  /** For people (`Left soft key`). */
  title: string;
  /** Its usual place on a phone; null for a connector, which is on no phone's front: the menu has it. */
  place: KeyPlace | null;
  /** Written on it (`5`, `C`), or by its sign (`Send`), where its name for people begins with it (`keyName`); empty for
   *  a key that shows a sign alone. */
  label: string;
  /** Its smaller label (`jkl`), if any. */
  sub?: string;
  /** The sign drawn on it in place of its label. */
  mark?: Mark;
  /** Its name in the keyboard's list where its title does not serve there (`Navigate up`). */
  line?: string;
  /** Its name in a sentence where its title in lower case does not read as one (`volume up key`). */
  words?: string;
}

type More = Pick<KeyInfo, "sub" | "mark" | "line" | "words">;

const key = (name: string, title: string, place: KeyPlace | null, label = "", more: More = {}): KeyInfo => ({
  name,
  title,
  place,
  label,
  ...more,
});
type Nav = Extract<KeyPlace, { on: "nav" }>;
type Beside = Extract<KeyPlace, { on: "beside" }>;
type Edge = Extract<KeyPlace, { on: "edge" }>;
const nav = (at: Nav["at"]): KeyPlace => ({ on: "nav", at });
const beside = (side: Beside["side"], half: Beside["half"]): KeyPlace => ({ on: "beside", side, half });
const pad = (row: number, col: number): KeyPlace => ({ on: "pad", row, col });
const edge = (side: Edge["side"], slot: number): KeyPlace => ({ on: "edge", side, slot });

/** The keys, in the order the lists for people give them. */
export const KEYS: readonly KeyInfo[] = [
  key("up", "Navigation key: up", nav("up"), "", { mark: "up", line: "Navigate up" }),
  key("down", "Navigation key: down", nav("down"), "", { mark: "down", line: "Navigate down" }),
  key("left", "Navigation key: left", nav("left"), "", { mark: "left", line: "Navigate left" }),
  key("right", "Navigation key: right", nav("right"), "", { mark: "right", line: "Navigate right" }),
  key("select", "Middle selection key", nav("centre"), "", { mark: "bar", line: "Select" }),
  key("lsk", "Left soft key", beside("left", "upper"), "", { mark: "bar" }),
  key("rsk", "Right soft key", beside("right", "upper"), "", { mark: "bar" }),
  key("send", "Call key", beside("left", "lower"), "Send", { mark: "call", line: "Call" }),
  key("end", "End key", beside("right", "lower"), "End", { mark: "end", line: "End" }),
  key("edit", "Edit key", pad(0, 0), "", { mark: "edit", line: "Edit" }),
  key("menu", "Menu key", pad(0, 1), "", { mark: "menu", line: "Menu" }),
  key("clear", "Clear key", pad(0, 2), "C", { line: "Clear" }),
  key("0", "Key 0", pad(4, 1), "0"),
  key("1", "Key 1", pad(1, 0), "1"),
  key("2", "Key 2", pad(1, 1), "2", { sub: "abc" }),
  key("3", "Key 3", pad(1, 2), "3", { sub: "def" }),
  key("4", "Key 4", pad(2, 0), "4", { sub: "ghi" }),
  key("5", "Key 5", pad(2, 1), "5", { sub: "jkl" }),
  key("6", "Key 6", pad(2, 2), "6", { sub: "mno" }),
  key("7", "Key 7", pad(3, 0), "7", { sub: "pqrs" }),
  key("8", "Key 8", pad(3, 1), "8", { sub: "tuv" }),
  key("9", "Key 9", pad(3, 2), "9", { sub: "wxyz" }),
  key("*", "Star key", pad(4, 0), "*", { sub: "+", line: "Star" }),
  key("#", "Hash key", pad(4, 2), "#", { line: "Hash" }),
  key("power", "Power key", edge("top", 0), "Power", { mark: "power", line: "Power" }),
  key("volup", "Volume up", edge("left", 0), "+", { words: "volume up key" }),
  key("voldown", "Volume down", edge("left", 1), "-", { words: "volume down key" }),
  key("ptt", "Push-to-talk key", edge("right", 0), "PTT", { line: "Push-to-talk" }),
  key("charger", "Charger", null, "Charger"),
  key("headset", "Headset", null, "Headset"),
  key("hook", "Headset button", null, "Headset button"),
  key("usb", "USB cable", null, "USB cable"),
  key("simout", "SIM card", null, "SIM card"),
];

/** The phone a key is read on: its keys' names and the words its user guide has for them where they are the guide's
 *  own (a face's `names` and `titles`). */
export interface KeyFace {
  readonly names: readonly string[];
  readonly titles?: readonly (string | null)[] | undefined;
}

/** A key's facts, or undefined for a key this list does not know. */
export function keyInfo(name: string): KeyInfo | undefined {
  return KEYS.find((k) => k.name === name);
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

/** Whether the phone has a key that switches it on and off: one of its own, or the End key of a phone without one (the
 *  Nokia 1600). */
export function hasPowerKey(face: Pick<Face, "functions">): boolean {
  return face.functions.some((of) => of.includes("power"));
}

/** The digits' last row on the keypad. */
const LAST_ROW = 4;

/** What `keyPlaces` reads of a face. */
export type PlacedFace = Pick<Face, "names" | "kinds"> & Partial<Pick<Face, "places">>;

/** Where each of a phone's keys is on it, by the key's index in the face; null for a connector, which the menu has. The
 *  place its phone gives, else its key's usual one. A key with neither, and one whose place another key has, stand in
 *  rows of their own under the rest of the keypad: every key a person presses is on the phone, in a place of its own. */
export function keyPlaces(face: PlacedFace): (KeyPlace | null)[] {
  const own = face.names.map((_, k) => face.places?.[k] ?? null);
  // a key without a place, but a plug, is undefined until it gets one of the rows under the keypad
  const out = face.names.map((name, k) => {
    const place = own[k] ?? keyInfo(name)?.place;
    return place === undefined && face.kinds[k] === "plug" ? null : place;
  });
  // one key a place: the key whose phone gives it, else the first in the phone's order
  const holder = new Map<number, number>();
  const hold = (k: number) => {
    const place = out[k];
    if (place && !holder.has(placeOrder(place))) holder.set(placeOrder(place), k);
  };
  own.forEach((place, k) => {
    if (place !== null) hold(k);
  });
  out.forEach((_, k) => {
    hold(k);
  });
  const seated = out.map((place, k) => (place && holder.get(placeOrder(place)) !== k ? undefined : place));
  const last = Math.max(LAST_ROW, ...seated.map((p) => (p?.on === "pad" ? p.row : 0)));
  let spare = 0;
  return seated.map((place) => {
    if (place !== undefined) return place;
    const i = spare++;
    return pad(last + 1 + Math.floor(i / 3), i % 3);
  });
}

const NAV_ORDER = { up: 0, right: 1, down: 2, left: 3, centre: 4 } as const;
const EDGE_ORDER = { left: 0, right: 1, top: 2 } as const;

/** A place's number in the order a screen reader goes through a phone's keys, one for each place: the keys beside the
 *  navigation key, its arms and its middle, the keypad row by row, then the edges. */
export function placeOrder(p: KeyPlace): number {
  switch (p.on) {
    case "beside":
      return (p.half === "upper" ? 0 : 2) + (p.side === "left" ? 0 : 1);
    case "nav":
      return 10 + NAV_ORDER[p.at];
    case "pad":
      return 100 + 3 * p.row + p.col;
    case "edge":
      return 1000 * (1 + EDGE_ORDER[p.side]) + p.slot;
  }
}

/** The connectors the phone has, in the lists' order: the keys on no phone's front. */
export function connectorsOf(face: Pick<Face, "names">): number[] {
  return KEYS.flatMap((i) => (i.place === null && face.names.includes(i.name) ? [face.names.indexOf(i.name)] : []));
}

/** The side a key's tooltip is on; null for a key that has none. A key on an edge has one, for nothing is printed on it,
 *  and so has a key most phones have there, wherever its phone has it (the Nokia 2300's power key, on its front). */
export function tipSide(name: string, place: KeyPlace | null | undefined): Edge["side"] | null {
  if (place?.on === "edge") return place.side;
  const usual = keyInfo(name)?.place;
  return usual?.on === "edge" ? usual.side : null;
}

/** Such a key's tooltip: its name (on `face`, its guide's own words where it has them) and the PC keys that press
 *  it. */
export function edgeTip(name: string, bound: readonly string[], face?: KeyFace): string {
  const what = keyTitle(name, face);
  return bound.length > 0 ? `${what} (${bound.join(", ")})` : what;
}
