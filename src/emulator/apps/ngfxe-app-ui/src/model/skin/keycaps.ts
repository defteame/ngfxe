// SPDX-License-Identifier: MPL-2.0
// The words for the computer's keys, the same in the menu's Keyboard section, on the phone while that is open
// (`./keyLabels.ts`), at the pointer on a key and in the menus; and the key map at a glance (that section): which of
// them press which of this phone's keys, a line per phone key in families by where the keys usually are (`./keys.ts`'s
// list: navigation, soft keys, Call and End, the keys over the digits, digits with Star and Hash, the edges' keys, a
// keyboard's, connectors, then the keys the list does not know), each a cap; only keys this phone has, and of those the
// ones that a person reaches now. The digits and a keyboard's program keys are a line each, and so are the ends of a
// line, of a text and the pages, which a phone does with several of its keys and a computer with one, and marking text
// and copying it; one line stands for all of a keyboard's keys that are the computer's own by name.
// `../../features/phone/menu/KeymapSummary.tsx` draws it.

import { MODS, modifierOf, onMac } from "@ngfxe/core";

import type { Face } from "../../core/types";
import { BOARD, boardKey, isBoardKey, isMiddle, KEYS, keyInfo, type KeyFace, type KeyPlace, keyTitle } from "./keys";

export { reachedOn } from "@ngfxe/core";

/** A key of the computer's, with those held with it. */
export interface Cap {
  /** What is written on each, a cap for each: `Alt`, `1`; on a Mac `⌃`, `⌥`, `1`. */
  parts: string[];
  /** The same in a line of words: `Alt 1`; on a Mac `⌃⌥1`. */
  text: string;
  /** The key map's own word for it (`NumpadMultiply`, `Alt+1`). */
  name: string;
}

/** What a cap says for a key the map names in a longer word: the arrows as glyphs, a keyboard's own legends. */
const LEGEND: Record<string, string> = {
  Up: "↑",
  Down: "↓",
  Left: "←",
  Right: "→",
  Escape: "Esc",
  PageUp: "PgUp",
  PageDown: "PgDn",
  Insert: "Ins",
  Delete: "Del",
  Minus: "-",
  Plus: "+",
  Equals: "=",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Semicolon: ";",
  Quote: "'",
  LeftBracket: "[",
  RightBracket: "]",
  Backslash: "\\",
  Backquote: "`",
  AltLeft: "Alt",
  AltRight: "Right Alt",
  ControlLeft: "Ctrl",
  ControlRight: "Right Ctrl",
  ShiftLeft: "Shift",
  ShiftRight: "Right Shift",
  ContextMenu: "Menu",
  NumpadAdd: "Num +",
  NumpadSubtract: "Num −",
  NumpadMultiply: "Num *",
  NumpadDivide: "Num /",
  NumpadDecimal: "Num .",
  NumpadEnter: "Num Enter",
};

/** The legends a Mac's keyboard has otherwise: its F keys, and the keys a small one has under its arrows, with fn. */
const MAC_LEGEND: Record<string, string> = {
  Enter: "Return",
  Backspace: "Delete",
  Delete: "fn Delete",
  Home: "fn ←",
  End: "fn →",
  PageUp: "fn ↑",
  PageDown: "fn ↓",
  AltLeft: "Option",
  AltRight: "Right Option",
  ControlLeft: "Control",
  ControlRight: "Right Control",
};

/** One key's legend, without its modifiers. */
function legend(key: string, mac: boolean): string {
  const macs = MAC_LEGEND[key];
  if (mac && macs !== undefined) return macs;
  if (mac && /^F\d+$/.test(key)) return `fn ${key}`;
  const known = LEGEND[key];
  if (known !== undefined) return known;
  const pad = /^Numpad(\d)$/.exec(key);
  return pad ? `Num ${pad[1] ?? ""}` : key;
}

/** The key map's Alt on a Mac: Control with Option. */
export const MAC_ALT = "⌃⌥";

/** A Mac's signs for the keys held with one, in the order a Mac writes them. */
const MAC_SIGNS = ["⌃", "⌥", "⇧", "⌘"];
/** Those of the key map's words on a Mac: its Alt is Control with Option there, since Option alone types signs. */
const MAC_MAP: Record<string, string> = { Ctrl: "⌃", Alt: MAC_ALT, Shift: "⇧", Option: "⌥", Command: "⌘" };
/** Those of a shortcut of the window's: its Ctrl is the Command key there (`@ngfxe/core`'s `shortcutOf`). */
const MAC_WINDOW: Record<string, string> = { Ctrl: "⌘", Alt: "⌥", Shift: "⇧" };

function cap(name: string, mac: boolean, signs: Record<string, string>): Cap {
  const held = name.split("+");
  // a key named `+` is no modifier's separator: none of the map's keys is, so the last part is the key
  const key = legend(held.pop() ?? name, mac);
  const fn = key.startsWith("fn ");
  const keys = fn ? ["fn", key.slice(3)] : [key];
  if (!mac) return { parts: [...held, ...keys], text: [...held, key].join(" "), name };
  const said = held.map((m) => signs[m] ?? m).join("");
  const mods = MAC_SIGNS.filter((sign) => said.includes(sign));
  return { parts: [...mods, ...keys], text: `${mods.join("")}${fn && mods.length > 0 ? " " : ""}${key}`, name };
}

/** A key of the key map (`Up`, `Numpad5`, `Alt+1`) as this computer's keyboard writes it: its modifiers kept, on a Mac
 *  as its signs. */
export const capOf = (name: string, mac = onMac()): Cap => cap(name, mac, MAC_MAP);

/** A window's shortcut (`Ctrl+Equals`) so. */
export const shortcutCap = (name: string, mac = onMac()): Cap => cap(name, mac, MAC_WINDOW);

/** The keys of the key map for a phone's key that this computer has: Command and Option are a Mac's, and the key for a
 *  menu is on no Mac's keyboard. */
export function keysHere(bound: readonly string[], mac = onMac()): readonly string[] {
  return bound.filter((k) => (mac ? !/(^|\+)ContextMenu$/.test(k) : !/(^|\+)(Command|Option)\+/.test(k)));
}

/** Of several keys that press the same one, the one it is called by where there is room for one: the shortest, of those
 *  the first; none where no key presses it. */
export function bestCap(bound: readonly string[], mac = onMac()): Cap | undefined {
  const caps = keysHere(bound, mac).map((k) => capOf(k, mac));
  const least = Math.min(...caps.map((c) => Array.from(c.text).length));
  return caps.find((c) => Array.from(c.text).length === least);
}

/** What the lists call a phone's key: its phone's guide's own words, else its name there, else its title, a keyboard's
 *  without the word *key* (`Desk`, `Volume up`, `Left soft key`). */
export function lineName(name: string, face?: KeyFace): string {
  const title = keyTitle(name, face);
  const info = keyInfo(name);
  if (title !== info?.title) return title;
  return info.line ?? (isBoardKey(name) ? title.replace(/ key$/, "") : title);
}

/** The caps of the computer's keys that press the phone's key `name`, those `bound` to it: for star and hash first
 *  their signs, which press them wherever a layout has them (`@ngfxe/core`'s `typedBy`). */
function capsOf(name: string, bound: readonly string[]): Cap[] {
  return [...(name === "*" || name === "#" ? [name] : []), ...keysHere(bound)].map((k) => capOf(k));
}

/** The same in a line (`F3, Num +`), or null where none does. */
export function keysSaid(name: string, bound: readonly string[]): string | null {
  const caps = capsOf(name, bound);
  return caps.length === 0 ? null : caps.map((c) => c.text).join(", ");
}

/** A phone key's name and the computer's keys that press it, in the section's words: `Desk · Alt 1`. */
export function keyTip(name: string, bound: readonly string[], face?: KeyFace): string {
  const said = keysSaid(name, bound);
  return said === null ? lineName(name, face) : `${lineName(name, face)} · ${said}`;
}

/** The computer's keys that are a phone's of another word (`kb-` aside): the rest have the same one (`Enter`, `Up`). */
const SAME: Record<string, string> = {
  Escape: "esc",
  ShiftLeft: "lshift",
  ShiftRight: "rshift",
  ControlLeft: "ctrl",
  ControlRight: "ctrl",
};

/** What a phone's key is called on the computer, where that is another name than its own; undefined for a key that no
 *  key presses, one that types the sign on it, one that the computer has too, and Caps: the computer's own Caps Lock
 *  types capitals by itself, and another key that presses the phone's would be taken for it. */
export function otherName(name: string, bound: readonly string[], mac = onMac()): string | undefined {
  const types = name.length === 1 || (isBoardKey(name) && keyInfo(name)?.label.length === 1);
  if (types || name === BOARD.caps) return undefined;
  const own = name.replace(/^kb-/, "");
  if (bound.some((k) => (SAME[k] ?? k.toLowerCase()) === own)) return undefined;
  return bestCap(bound, mac)?.text;
}

/** Whether a key of a phone's keyboard is pressed by the computer's key of the same name or sign, its number block's
 *  too, and by no other. */
function isItself(name: string, bound: readonly string[]): boolean {
  if (!isBoardKey(name)) return false;
  const [own, sign] = [name.replace(/^kb-/, ""), keyInfo(name)?.label.toLowerCase()];
  const here = keysHere(bound).map((k) => k.replace(/^Numpad(?=\d|Enter)/, ""));
  return (
    here.length > 0 && here.every((k) => (SAME[k] ?? k.toLowerCase()) === own || capOf(k).text.toLowerCase() === sign)
  );
}

/** A phone key (or a run of them: the arrows, the digits) on a line, with the PC keys that press it. */
export interface SummaryItem {
  /** The phone keys it stands for, by name. */
  keys: string[];
  /** For people and assistive technology: the phone key and every PC key (`Left soft key: Enter, Num Enter, F1`). */
  title: string;
  /** Every PC key that presses it, as caps; of a run, its two ends (`range`). */
  caps: Cap[];
  /** The caps are the two ends of a run (`0` – `9`). */
  range: boolean;
}

/** A line of the summary: what a person looks for, its keys, or what is `said` in their place; `split`, the first line
 *  of a family after another. */
export interface SummaryLine {
  id: string;
  label: string;
  items: SummaryItem[];
  said?: string;
  split: boolean;
}

function item(key: string, bound: readonly string[], face?: KeyFace): SummaryItem {
  return {
    keys: [key],
    title: `${keyTitle(key, face)}: ${keysSaid(key, bound) ?? "no keyboard key"}`,
    caps: capsOf(key, bound),
    range: false,
  };
}

/** Phone keys a keyboard presses in step, each by the key of its own sign: one line where every one of them this phone
 *  has is pressed so and by nothing else (`0`…`9`, `Numpad0`…`Numpad9`), each run of PC keys an item of its two ends. */
interface Run {
  id: string;
  label: string;
  /** What its keys are called together, before the first one's sign and the last one's. */
  title: string;
  /** Its phone keys in the order of their signs, each `[name, sign]`. */
  keys: readonly (readonly [string, string])[];
  /** The PC keys that press the key of a sign, a run each. */
  by: readonly ((sign: string) => string)[];
}

const signed = (signs: string, name: (sign: string) => string) =>
  Array.from(signs, (sign) => [name(sign), sign] as const);

/** The keys over a keyboard's digits, from the left: a program each. */
const PROGRAMS = ["desk", "telephone", "messaging", "web", "contacts", "documents", "calendar", "myown"];

const RUNS: readonly Run[] = [
  {
    id: "digits",
    label: "Digits",
    title: "Keys",
    keys: signed("0123456789", (d) => d),
    by: [(d) => d, (d) => `Numpad${d}`],
  },
  {
    id: "cba",
    label: "Command buttons",
    title: "Command buttons",
    keys: signed("1234", (n) => `cba${n}`),
    by: [(n) => `F${n}`],
  },
  {
    id: "kb-programs",
    label: "Desk to My own",
    title: "Program keys",
    keys: PROGRAMS.map((name, i) => [boardKey(name), String(i + 1)] as const),
    by: [(n) => `Alt+${n}`],
  },
];
const RUN_OF = new Map(RUNS.flatMap((run) => run.keys.map(([name]) => [name, run] as const)));

/** The directions of a phone's key that has them, each pressed by its arrow in the built-in map, alone or with the same
 *  keys held: one line. */
interface Arms {
  id: string;
  label: string;
  /** The PC key of each. */
  by: Record<string, string>;
}

const arms = (id: string, label: string, name: (way: string) => string): Arms => ({
  id,
  label,
  by: { [name("up")]: "Up", [name("down")]: "Down", [name("left")]: "Left", [name("right")]: "Right" },
});
export const ARMS: readonly Arms[] = [
  arms("navigate", "Navigate", (way) => way),
  arms("kb-arrows", "Arrow keys", boardKey),
  arms("kb-stick-arms", "Joystick", (way) => boardKey(`stick-${way}`)),
];

/** What is held with the arrows for the directions `keys` (`Alt+`, or nothing), where each of them is pressed by its own
 *  arrow so and by nothing else; undefined where one is not. */
export function heldWithArrows(
  by: Arms["by"],
  keys: readonly string[],
  bindings: Readonly<Record<string, string[]>>,
): string | undefined {
  const held = keys.map((k) => {
    const [bound, ...more] = keysHere(bindings[k] ?? []);
    const arrow = by[k] ?? "";
    const own = more.length === 0 && bound !== undefined && (bound === arrow || bound.endsWith(`+${arrow}`));
    return own ? bound.slice(0, bound.length - arrow.length) : undefined;
  });
  return held.every((h) => h === held[0]) ? held[0] : undefined;
}

/** What a phone does with several of its keys (`Face.strokes`) and a computer with its own for it: a line for those that
 *  go together, its id, its label and their names. */
type Does = readonly [string, string, readonly string[]];

/** What a keyboard does so. */
const DOES: readonly Does[] = [
  ["line-ends", "Start and end of the line", ["home", "end"].map(boardKey)],
  ["text-ends", "Start and end of the text", ["text-start", "text-end"].map(boardKey)],
  ["pages", "A page up and down", ["page-up", "page-down"].map(boardKey)],
  ["words", "A word left and right", ["word-left", "word-right"].map(boardKey)],
  ["paragraphs", "A paragraph up and down", ["paragraph-up", "paragraph-down"].map(boardKey)],
  ["delete", "Delete to the right", ["delete"].map(boardKey)],
  ["zoom", "Zoom in and out", ["zoom-in", "zoom-out"].map(boardKey)],
];

/** What a phone's navigation key and its soft keys do with the Edit key held. */
const EDITS: readonly Does[] = [
  ["marks", "Mark text", ["mark-up", "mark-down", "mark-left", "mark-right"]],
  ["copy-paste", "Copy and paste", ["copy", "paste"]],
];

/** What zooms with the Ctrl of a phone's keyboard held, and with a Mac's Command: the sign, whatever key types it
 *  (`@ngfxe/core`'s `strokeOfSign`). */
const ZOOMS: Record<string, string> = { [boardKey("zoom-in")]: "Plus", [boardKey("zoom-out")]: "Minus" };

/** The computer's keys for what the phone does with several of its own: those the key map gives it, and, where its Ctrl
 *  is one of them and is the computer's too, Ctrl held with the computer's key for the rest (`Ctrl+Home`). */
function strokeKeys(name: string, face: ListedFace, bindings: Record<string, string[]>): string[] {
  const { names, strokes = [], typing } = face;
  const stroke = strokes.find((s) => s.name === name);
  if (stroke === undefined) return [];
  const own = bindings[name] ?? [];
  const ctrl = typing?.ctrl;
  if (ctrl === undefined || !(bindings[names[ctrl] ?? ""] ?? []).some((k) => modifierOf(k) === MODS.ctrl)) return own;
  const sign = ZOOMS[name];
  if (sign !== undefined) return [...own, `Command+${sign}`, `Ctrl+${sign}`];
  const held = stroke.held ?? [];
  if (!held.includes(ctrl)) return own;
  const rest = held.filter((k) => k !== ctrl).join(" ");
  const alone = rest === "" ? names[stroke.key] : undefined;
  const other = strokes.find((s) => s.key === stroke.key && s.held?.join(" ") === rest)?.name;
  const keys = bindings[alone ?? other ?? ""] ?? [];
  return [...own, ...keys.filter((k) => !k.includes("+")).map((k) => `Ctrl+${k}`)];
}

/** The lines of `all` that `face` does, each where every name of it has a key. */
function doesLines(all: readonly Does[], face: ListedFace | undefined, bindings: Record<string, string[]>): Line[] {
  if (face === undefined) return [];
  return all.flatMap(([id, label, does]) => {
    const items = does.flatMap((name) => {
      const best = bestCap(strokeKeys(name, face, bindings));
      const title = `${label}: ${best?.text ?? ""}`;
      return best === undefined ? [] : [{ keys: [name], title, caps: [best], range: false }];
    });
    return items.length === does.length ? [{ id, label, items }] : [];
  });
}

/** The line of a plus, on a phone that writes one with its star key (`Face.strokes`): its sign types it wherever a
 *  layout has it (`@ngfxe/core`'s `strokeOfSign`), and the number block's unless the key map gives that one another. */
function plusLines(face: ListedFace | undefined, bindings: Record<string, string[]>): Line[] {
  if (face?.strokes?.some((s) => s.name === "plus") !== true) return [];
  const taken = Object.values(bindings).flat();
  const caps = ["Plus", "NumpadAdd"].filter((k) => !taken.includes(k)).map((k) => capOf(k));
  const title = `Plus: ${caps.map((c) => c.text).join(", ")}`;
  return [{ id: "plus", label: "Plus", items: [{ keys: ["plus"], title, caps, range: false }] }];
}

/** A line before the families have their order. */
type Line = Omit<SummaryLine, "split">;

/** What the lists read of a phone's face. */
export type ListedFace = KeyFace & Partial<Pick<Face, "strokes" | "typing">>;

/** How many families there are (`familyOf`), the navigation key's the first, a keyboard's and the connectors' the last
 *  two. */
const FAMILY_COUNT = 8;
const NAVIGATION = 0;
const KEYBOARDS = FAMILY_COUNT - 2;

/** The family of a key usually at `place`: a part of the phone people look for, not a phone's own layout. A key whose
 *  place only its phone gives is a keyboard's. */
function familyOf(place: KeyPlace | null | undefined): number {
  if (place === null) return FAMILY_COUNT - 1;
  switch (place?.on) {
    case "nav":
      return NAVIGATION;
    case "beside":
      return place.half === "upper" ? 1 : 2;
    case "pad":
      return place.row === 0 ? 3 : 4;
    case "edge":
      return 5;
    case "display":
    case "keyboard":
    case undefined:
      return KEYBOARDS;
  }
}

/** The families in their order, each the ids of its lines: a phone key's name, a run's where its first key is. */
const FAMILIES: readonly (readonly string[])[] = Array.from({ length: FAMILY_COUNT }, (_, family) => [
  ...new Set(KEYS.filter((k) => familyOf(k.place) === family).map((k) => RUN_OF.get(k.name)?.id ?? k.name)),
]);

/** The line of a keyboard's keys that have none of their own. */
const REST: Line = { id: "kb-rest", label: "All other keys", items: [], said: "the same key" };

/** A run's lines: one, or a line for each of its keys (`Run`). */
function runLines(run: Run, has: (key: string) => boolean, bindings: Record<string, string[]>, face?: KeyFace): Line[] {
  const of = (name: string) => bindings[name] ?? [];
  const have = run.keys.filter(([name]) => has(name));
  const whole = run.by.filter((f) => have.every(([name, sign]) => of(name).includes(f(sign))));
  const alone = have.every(([name, sign]) => of(name).every((k) => whole.some((f) => f(sign) === k)));
  const [first, last] = [have[0]?.[1] ?? "", have.at(-1)?.[1] ?? ""];
  if (whole.length === 0 || have.length < 2 || !alone)
    return have.map(([name]) => ({ id: name, label: lineName(name, face), items: [item(name, of(name), face)] }));
  const said = whole.map((f) => `${capOf(f(first)).text}–${capOf(f(last)).text}`).join(", ");
  return [
    {
      id: run.id,
      label: run.label,
      items: whole.map((f) => ({
        keys: have.map(([name]) => name),
        title: `${run.title} ${first} to ${last}: ${said}`,
        caps: [capOf(f(first)), capOf(f(last))],
        range: true,
      })),
    },
  ];
}

/** The keys that a computer's key presses only where a person gives them one, and that the menus have: a power key, and
 *  what is plugged in. */
const inMenus = (name: string): boolean => name === "power" || keyInfo(name)?.place === null;

/** Those of them that no key presses, by their names in the lists. */
export function menusHave(face: KeyFace, bindings: Record<string, string[]>): string[] {
  return KEYS.filter((k) => face.names.includes(k.name) && inMenus(k.name))
    .filter((k) => keysHere(bindings[k.name] ?? []).length === 0)
    .map((k) => lineName(k.name, face));
}

/**
 * The key map as lines: `names` — the phone's keys (its face's) —, `bindings` — each phone key's PC keys, in the key
 * map's words; a key named by `face`'s guide in words of its own is called by them. Keys pressed in step are one line
 * (`Run`), and so are the four directions of a key where each is pressed by its arrow (`Arms`). What the phone does with
 * several keys and the computer with its own comes under its keyboard's keys (`DOES`) or its navigation key (`EDITS`).
 * A key the families do not know comes last, a line each; one that the menus have and no key presses has none
 * (`menusHave`). Only what is `reached` in the phone's position now has a line: the same key of the computer may press
 * another key in the next. A keyboard's keys that are the computer's own by name (`isItself`) are one line for all, after
 * those that differ.
 */
export function keySummary(
  names: readonly string[],
  bindings: Record<string, string[]>,
  face?: ListedFace,
  reached: (key: string) => boolean = () => true,
): SummaryLine[] {
  const has = (k: string) => names.includes(k);
  const line = (k: string): Line => ({
    id: k,
    label: lineName(k, face),
    items: [item(k, bindings[k] ?? [], face)],
  });
  const known = new Set(KEYS.map((k) => k.name));
  const families: Line[][] = [];
  FAMILIES.forEach((family, at) => {
    const lines: Line[] = [];
    for (const k of family) {
      const run = RUNS.find((r) => r.id === k);
      if (run) lines.push(...runLines(run, has, bindings, face));
      else if (has(k) && !(inMenus(k) && keysHere(bindings[k] ?? []).length === 0)) lines.push(line(k));
      if (k === "#") lines.push(...plusLines(face, bindings));
    }
    // the arrows say which way they press: one line, where the first of them was, or before the key's middle
    for (const { id, label, by } of ARMS) {
      const ways = lines.filter((l) => l.id in by).map((l) => l.id);
      if (ways.length < 2 || heldWithArrows(by, ways, bindings) === undefined) continue;
      const first = lines.findIndex((l) => l.id in by || isMiddle(l.id));
      const rest = lines.filter((l) => !(l.id in by));
      const one = { id, label, items: Object.keys(by).flatMap((k) => (ways.includes(k) ? line(k).items : [])) };
      lines.splice(0, lines.length, ...rest.slice(0, first), one, ...rest.slice(first));
    }
    if (at === NAVIGATION) lines.push(...doesLines(EDITS, face, bindings));
    if (lines.length > 0) families.push(lines);
    const does = at === KEYBOARDS ? doesLines(DOES, face, bindings) : [];
    if (does.length > 0) families.push(does);
  });
  const others = names.filter((n, i) => !known.has(n) && names.indexOf(n) === i);
  if (others.length > 0) families.push(others.map(line));
  // the button of a headset is on no phone, so it is within reach in each position
  const near = (k: string) => keyInfo(k)?.place === null || reached(k);
  const now = families.map((lines) => lines.filter((l) => l.items.some((it) => it.keys.some(near))));
  const itself = (l: Line) => l.items.every((it) => it.keys.every((k) => has(k) && isItself(k, bindings[k] ?? [])));
  const differ = now.map((lines) => lines.filter((l) => !itself(l)));
  const all = now.some((lines) => lines.some(itself)) ? [...differ, [REST]] : differ;
  return all
    .filter((lines) => lines.length > 0)
    .flatMap((lines, f) => lines.map((l, i) => ({ ...l, split: f > 0 && i === 0 })));
}
