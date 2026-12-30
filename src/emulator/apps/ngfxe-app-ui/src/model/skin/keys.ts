// SPDX-License-Identifier: MPL-2.0
// The phones' keys, the one list of them (`KEYS`): what a key is called, where it usually is on a phone, what is
// printed on it, and what the lists call it. Nothing else in the page asks for a key by name to lay it out or draw it:
// a new kind of key is a row here (and a line in the built-in `keymap.ini`), and a new phone with known keys is none.
//
// A phone whose key is somewhere else gives its place (its face's `places`: the Nokia 2300's power key, on its front),
// and one whose user guide calls a key in words of its own gives those (`titles`: a Navi key), as one does that prints
// another sign on it (`marks`: the bars on the Nokia 7710's Menu key). A key a board names that
// is not in the list is itself: its name is its title and what is printed on it, and it stands under the digits
// (`keyPlaces`), so a phone's every key is on the drawn phone.
//
// The digits' letters are the ITU E.161 ones every keypad of the period printed. A keyboard's keys (`kb-`) have no usual
// place, their phone gives each; the signs over their own are those of the Nokia 9500's keyboard for English.

import type { Face, KeyMark, KeyPlace, PowerKey } from "../../core/types";

export type { KeyPlace };

/** A sign drawn on a key: a bar, an arrow, the handset lifted and in its cradle (`./handset.ts`), and the line drawings
 *  of `./marks.ts`. */
export type Mark = "bar" | Arrow | "call" | "end" | LineMark;

/** The way an arrow points. */
export type Arrow = "up" | "right" | "down" | "left";

/** A sign drawn by `./marks.ts`: the usual one of a key, or one that a phone has of its own. */
export type LineMark =
  | "menu"
  | "home"
  | "edit"
  | "power"
  | "voice"
  | "volume"
  | "talk"
  | "shift"
  | "tab"
  | "enter"
  | "back"
  | `arrow_${Arrow}`
  | KeyMark;

/** What a keyboard's key types beside its own sign, printed smaller on it. */
export interface Signs {
  /** With the Shift key. */
  readonly shift?: string;
  /** With the Chr key. */
  readonly chr?: string;
}

/** What a keyboard's key does with the Chr key beside typing, printed on it as a small drawing. */
export type ChrAct = "synchronise" | "zoom in" | "zoom out" | "Bluetooth" | "infrared" | "light";

interface KeyInfo {
  /** The board's name for it. */
  name: string;
  /** For people (`Left soft key`). */
  title: string;
  /** Its usual place on a phone; null for a connector, which is on no phone's front: the menu has it; undefined for a
   *  key only its phone knows the place of (a keyboard's, a command button). */
  place: KeyPlace | null | undefined;
  /** Written on it (`5`, `C`), or by its sign (`Send`), where its name for people begins with it (`keyName`); empty for
   *  a key that shows a sign alone. */
  label: string;
  /** Its smaller label (`jkl`), if any. */
  sub?: string;
  /** The sign drawn on it in place of its label. */
  mark?: Mark;
  /** The sign on the page's button for it beside a phone's picture (`./edgePills.ts`), where the key has none of its own
   *  or one that means nothing away from its phone (`+`). */
  rim?: LineMark;
  /** The other signs on a keyboard's key. */
  signs?: Signs;
  /** What a keyboard's key does with the Chr key, where that is no sign it types. */
  withChr?: ChrAct;
  /** Its name in the keyboard's list where its title does not serve there (`Navigate up`). */
  line?: string;
  /** Its name in a sentence where its title in lower case does not read as one (`volume up key`). */
  words?: string;
  /** Of a key beside a display that shows what it does: its name where it is drawn away from that word, and which of
   *  them it is from the top, of how many. */
  away?: { readonly word: string; readonly nth: number; readonly of: number };
}

type More = Pick<KeyInfo, "sub" | "mark" | "rim" | "signs" | "withChr" | "line" | "words" | "away">;

const key = (name: string, title: string, place: KeyInfo["place"], label = "", more: More = {}): KeyInfo => ({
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

/** The board's name for a key of a keyboard. */
export const boardKey = (name: string): string => `kb-${name}`;
/** A key of a keyboard that types a sign, `label` on it. */
const typed = (name: string, title: string, label: string, signs?: Signs, withChr?: ChrAct): KeyInfo =>
  key(boardKey(name), title, undefined, label, { ...(signs && { signs }), ...(withChr && { withChr }) });
/** One that does something: with a word on it, or drawn with a sign. */
const worked = (name: string, title: string, on: string | Pick<More, "mark" | "withChr">): KeyInfo =>
  typeof on === "string" ? key(boardKey(name), title, undefined, on) : key(boardKey(name), title, undefined, "", on);
/** A digit of it: the phone's keypad has one of the same sign. */
const digit = (d: string, signs: Signs): KeyInfo => typed(d, `Keyboard ${d}`, d, signs);

/** The keys of a phone with a keyboard, row by row, after the command buttons beside its display. */
const KEYBOARD: readonly KeyInfo[] = [
  ...["1", "2", "3", "4"].map((n, nth, all) =>
    key(`cba${n}`, `Command button ${n}`, undefined, "", {
      mark: "bar",
      away: { word: `Command ${n}`, nth, of: all.length },
    }),
  ),
  worked("desk", "Desk key", "Desk"),
  worked("telephone", "Telephone key", "Telephone"),
  worked("messaging", "Messaging key", "Messaging"),
  worked("web", "Web key", "Web"),
  worked("contacts", "Contacts key", "Contacts"),
  worked("documents", "Documents key", "Documents"),
  worked("calendar", "Calendar key", "Calendar"),
  worked("myown", "My own key", "My own"),
  worked("esc", "Esc key", "Esc"),
  digit("1", { shift: "!" }),
  digit("2", { shift: "@" }),
  digit("3", { shift: "#" }),
  digit("4", { shift: "$", chr: "€" }),
  digit("5", { shift: "%", chr: "^" }),
  digit("6", { shift: "-", chr: "_" }),
  digit("7", { shift: "&" }),
  digit("8", { shift: "*" }),
  digit("9", { shift: "(", chr: "{" }),
  digit("0", { shift: ")", chr: "}" }),
  typed("equals", "Equals key", "=", { shift: "+" }, "synchronise"),
  worked("backspace", "Backspace key", { mark: "back" }),
  worked("tab", "Tab key", { mark: "tab" }),
  ...Array.from("qwertyuiop", (c) => typed(c, `Key ${c.toUpperCase()}`, c.toUpperCase())),
  typed("hash", "Bracket key", "[", { shift: "]", chr: "|" }),
  worked("enter", "Enter key", { mark: "enter" }),
  worked("caps", "Caps key", "Caps"),
  ...Array.from("asdfghjkl", (c) => typed(c, `Key ${c.toUpperCase()}`, c.toUpperCase())),
  typed("semicolon", "Semicolon key", ";", { shift: ":" }),
  typed("quote", "Quote key", "'", { shift: '"', chr: "~" }),
  worked("lshift", "Left Shift key", { mark: "shift" }),
  ...Array.from("zxcvbnm", (c) => typed(c, `Key ${c.toUpperCase()}`, c.toUpperCase())),
  worked("up", "Arrow key: up", { mark: "arrow_up", withChr: "zoom in" }),
  typed("slash", "Slash key", "/", { shift: "?", chr: "\\" }),
  worked("rshift", "Right Shift key", { mark: "shift" }),
  worked("ctrl", "Ctrl key", "Ctrl"),
  worked("func", "Chr key", "Chr"),
  typed("comma", "Comma key", ",", { shift: "<" }),
  typed("fullstop", "Full stop key", ".", { shift: ">" }),
  worked("space", "Space key", { mark: "bar", withChr: "light" }),
  worked("left", "Arrow key: left", { mark: "arrow_left", withChr: "Bluetooth" }),
  worked("down", "Arrow key: down", { mark: "arrow_down", withChr: "zoom out" }),
  worked("right", "Arrow key: right", { mark: "arrow_right", withChr: "infrared" }),
  worked("menu", "Menu key", "Menu"),
  { ...worked("stick", "Joystick", { mark: "bar" }), line: "Joystick, pressed" },
  ...(["up", "right", "down", "left"] as const).map((d) => worked(`stick-${d}`, `Joystick: ${d}`, { mark: d })),
];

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
  // beside a wide display, and on the edge over it: their phone gives their places
  key("home", "Home key", undefined, "", { mark: "home", line: "Home" }),
  key("back", "Back key", undefined, "", { mark: "back", line: "Back" }),
  // what they do on the phone that has them, by its user guide
  key("app1", "Zoom key", undefined, "A", { line: "Zoom" }),
  key("app2", "Switch view key", undefined, "B", { line: "Switch view" }),
  key("voice", "Voice key", undefined, "Voice", { mark: "voice", line: "Voice" }),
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
  key("volup", "Volume up", edge("left", 0), "+", { rim: "volume", words: "volume up key" }),
  key("voldown", "Volume down", edge("left", 1), "-", { rim: "volume", words: "volume down key" }),
  key("ptt", "Push-to-talk key", edge("right", 0), "PTT", { rim: "talk", line: "Push-to-talk" }),
  key("charger", "Charger", null, "Charger"),
  key("headset", "Headset", null, "Headset"),
  key("hook", "Headset button", null, "Headset button"),
  key("usb", "USB cable", null, "USB cable"),
  key("simout", "SIM card", null, "SIM card"),
  ...KEYBOARD,
];

/** The phone a key is read on: its keys' names and the words its user guide has for them where they are the guide's
 *  own (a face's `names` and `titles`). */
export interface KeyFace {
  readonly names: readonly string[];
  readonly titles?: readonly (string | null)[] | undefined;
  /** The signs printed on its keys where they are its own. */
  readonly marks?: readonly (KeyMark | null)[] | undefined;
}

/** The keys of a keyboard the page asks for by what they are there for, by their names here alone. */
export const BOARD = {
  /** Held for another key's third sign. */
  chr: boardKey("func"),
  /** Held for a program's command. */
  ctrl: boardKey("ctrl"),
  /** Kept by one press until the next. */
  caps: boardKey("caps"),
  /** Out of a menu, and into it. */
  leave: [boardKey("esc"), boardKey("menu")],
  /** Held with another one by a thumb beside it. */
  hold: [boardKey("func"), boardKey("lshift")],
  /** On to the next field, and into it. */
  go: [boardKey("tab"), boardKey("enter")],
  /** The same with the one that takes a letter back between them. */
  line: [boardKey("tab"), boardKey("backspace"), boardKey("enter")],
  arrows: ["left", "up", "down", "right"].map(boardKey),
} as const;

const OF_BOARD: ReadonlySet<string> = new Set(KEYBOARD.map((k) => k.name));

/** Whether a key is a keyboard's, or one of the command buttons beside its display. */
export const isBoardKey = (name: string): boolean => OF_BOARD.has(name);

/** Whether a key is the middle of a five-way key: a press of it says yes. */
export const isMiddle = (name: string): boolean => name === "select" || name === boardKey("stick");

/** Whether a text is typed with the phone's own keys: it has a keypad's digits, or a keyboard's letters. */
export const hasTypingKeys = (face: Pick<Face, "names">): boolean =>
  ["5", boardKey("a")].some((k) => face.names.includes(k));

/** A key's facts, or undefined for a key this list does not know. */
export function keyInfo(name: string): KeyInfo | undefined {
  return KEYS.find((k) => k.name === name);
}

/** The sign that `face` has of its own on its key `name`, in the place of the usual one or its word. */
export const ownMark = (name: string, face?: KeyFace): KeyMark | undefined =>
  face?.marks?.[face.names.indexOf(name)] ?? undefined;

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

/** What the phone's power key switches (`Face.power_key`): the whole phone, at once or through a list of the phone's
 *  own that it opens, or, on one whose telephone is a part of its own, that alone. The key is one of its own, or the
 *  End key of a phone without one (the Nokia 1600); null where the phone has neither. */
export function powerKeyOf(face: Pick<Face, "functions" | "power_key">): PowerKey | null {
  return face.functions.some((of) => of.includes("power")) ? (face.power_key ?? "phone") : null;
}

/** Whether the phone has a power key that switches it off at once: one that switches its telephone alone leaves it on,
 *  and one that opens a list shows it first, for a person to choose there. */
export function hasPowerKey(face: Pick<Face, "functions" | "power_key">): boolean {
  return powerKeyOf(face) === "phone";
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

/** The part of a navigation key a key at `place` is, on the phone's own or on a keyboard's; undefined for any other
 *  key. */
export function navPart(place: KeyPlace): Nav["at"] | undefined {
  return place.on === "nav" ? place.at : place.on === "keyboard" ? place.part : undefined;
}

/** A place's number in the order a screen reader goes through a phone's keys, one for each place: the keys beside the
 *  navigation key, its arms and its middle, the keys beside the display from the top, the keypad row by row, a
 *  keyboard's keys row by row, then the edges. */
export function placeOrder(p: KeyPlace): number {
  switch (p.on) {
    case "beside":
      return (p.half === "upper" ? 0 : 2) + (p.side === "left" ? 0 : 1);
    case "nav":
      return 10 + NAV_ORDER[p.at];
    case "display":
      return 20 + 10 * EDGE_ORDER[p.side] + p.slot;
    case "pad":
      return 100 + 3 * p.row + p.col;
    case "keyboard":
      return 10_000 * (1 + p.row) + 10 * p.start + (p.part === undefined ? 0 : 1 + NAV_ORDER[p.part]);
    case "edge":
      return 10_000_000 * (1 + EDGE_ORDER[p.side]) + p.slot;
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
