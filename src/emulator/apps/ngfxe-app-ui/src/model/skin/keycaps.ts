// SPDX-License-Identifier: MPL-2.0
// The key map at a glance (the menu's Keyboard section): which PC keys press which of this phone's keys, a line per
// phone key in families by where the keys usually are (`./keys.ts`'s list: navigation, soft keys, Call and End, the
// keys over the digits, digits with Star and Hash, the edges' keys, a keyboard's, connectors, then the keys the list
// does not know), each PC key a cap; only keys this phone has. `../../features/phone/menu/KeymapSummary.tsx` draws it.

import { KEYS, type KeyFace, type KeyPlace, keyTitle } from "./keys";

/** A PC key as a key cap: what is written on it, and its name in the key map. */
export interface Cap {
  text: string;
  /** The key map's own word for it (`NumpadMultiply`, `Ctrl+Alt+5`): the tooltip's. */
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
  NumpadAdd: "Num +",
  NumpadSubtract: "Num −",
  NumpadMultiply: "Num *",
  NumpadDivide: "Num /",
  NumpadDecimal: "Num .",
  NumpadEnter: "Num Enter",
};

/** One key's legend, without its modifiers. */
function legend(key: string): string {
  const known = LEGEND[key];
  if (known !== undefined) return known;
  const pad = /^Numpad(\d)$/.exec(key);
  return pad ? `Num ${pad[1] ?? ""}` : key;
}

/** A PC key of the key map (`Up`, `Numpad5`, `Ctrl+Alt+5`) as a cap: its modifiers kept, its key as a keyboard
 *  writes it. */
export function capOf(name: string): Cap {
  const parts = name.split("+");
  // a key named `+` is no modifier's separator: none of the map's keys is, so the last part is the key
  const key = parts.pop() ?? name;
  return { text: [...parts, legend(key)].join("+"), name };
}

/** A phone key (or a run of them: the arrows, the digits) on a line, with the PC keys that press it. */
export interface SummaryItem {
  /** The phone keys it stands for, by name. */
  keys: string[];
  /** For people and assistive technology: the phone key and every PC key (`Left soft key: Enter, NumpadEnter, F1`). */
  title: string;
  /** Every PC key that presses it, as caps; of a run, its two ends (`range`). */
  caps: Cap[];
  /** The caps are the two ends of a run (`0` – `9`). */
  range: boolean;
}

/** A line of the summary: what a person looks for, its keys; `split`, the first line of a family after another. */
export interface SummaryLine {
  id: string;
  label: string;
  items: SummaryItem[];
  split: boolean;
}

function item(key: string, bound: readonly string[], face?: KeyFace): SummaryItem {
  return {
    keys: [key],
    title: `${keyTitle(key, face)}: ${bound.length === 0 ? "no keyboard key" : bound.join(", ")}`,
    caps: bound.map(capOf),
    range: false,
  };
}

const isDigit = (name: string) => /^\d$/.test(name);
const DIGIT_KEYS = KEYS.map((k) => k.name).filter(isDigit);

/** How many families there are (`familyOf`), the connectors' the last. */
const FAMILY_COUNT = 8;

/** The family of a key usually at `place`: a part of the phone people look for, not a phone's own layout. A key whose
 *  place only its phone gives is a keyboard's. */
function familyOf(place: KeyPlace | null | undefined): number {
  if (place === null) return FAMILY_COUNT - 1;
  switch (place?.on) {
    case "nav":
      return 0;
    case "beside":
      return place.half === "upper" ? 1 : 2;
    case "pad":
      return place.row === 0 ? 3 : 4;
    case "edge":
      return 5;
    case "display":
    case "keyboard":
    case undefined:
      return 6;
  }
}

/** The families in their order, each its keys' lines (a line's phone key, its label); the digits are one line, their
 *  keys and the arrows' made apart. */
const FAMILIES: readonly (readonly (readonly [string, string])[])[] = Array.from(
  { length: FAMILY_COUNT },
  (_, family) => {
    const keys = KEYS.filter((k) => familyOf(k.place) === family);
    const lines = keys.filter((k) => !isDigit(k.name)).map((k) => [k.name, k.line ?? k.title] as const);
    return keys.length > lines.length ? [["digits", "Digits"] as const, ...lines] : lines;
  },
);

/** The digits' runs: the PC keys that press the digits in step — the top row's, the numeric keypad's. */
const RUNS: readonly ((d: string) => string)[] = [(d) => d, (d) => `Numpad${d}`];

/**
 * The digits' lines: where every digit this phone has is pressed by a run's keys and by nothing else (`0`…`9`,
 * `Numpad0`…`Numpad9`), one line, each run an item of its two ends; else a line each.
 */
function digitLines(have: readonly string[], bindings: Record<string, string[]>): Omit<SummaryLine, "split">[] {
  const of = (d: string) => bindings[d] ?? [];
  const whole = RUNS.filter((f) => have.every((d) => of(d).includes(f(d))));
  const names = whole.flatMap((f) => have.map(f));
  const alone = have.every((d) => of(d).every((k) => names.includes(k)));
  if (whole.length === 0 || have.length < 2 || !alone)
    return have.map((d) => ({ id: d, label: keyTitle(d), items: [item(d, of(d))] }));
  const first = have[0] ?? "";
  const last = have[have.length - 1] ?? "";
  const said = whole.map((f) => `${f(first)}–${f(last)}`).join(", ");
  return [
    {
      id: "digits",
      label: "Digits",
      items: whole.map((f) => ({
        keys: [...have],
        title: `Keys ${first} to ${last}: ${said}`,
        caps: [capOf(f(first)), capOf(f(last))],
        range: true,
      })),
    },
  ];
}

/** The arrows the navigation key's arms are pressed by when the map is the built-in one. */
const ARROWS: Record<string, string> = { up: "Up", down: "Down", left: "Left", right: "Right" };

/**
 * The key map as lines: `names` — the phone's keys (its face's) —, `bindings` — each phone key's PC keys,
 * in the key map's words; a key named by `face`'s guide in words of its own is called by them. The navigation key's arms are one line of four arrows where each is pressed by its arrow
 * alone. A key the families do not know comes last, a line each.
 */
export function keySummary(
  names: readonly string[],
  bindings: Record<string, string[]>,
  face?: KeyFace,
): SummaryLine[] {
  const has = (k: string) => names.includes(k);
  const known = new Set<string>(DIGIT_KEYS);
  const families: Omit<SummaryLine, "split">[][] = [];
  for (const family of FAMILIES) {
    const lines: Omit<SummaryLine, "split">[] = [];
    for (const [k, label] of family) {
      known.add(k);
      if (k === "digits") lines.push(...digitLines(DIGIT_KEYS.filter(has), bindings));
      else if (has(k)) lines.push({ id: k, label, items: [item(k, bindings[k] ?? [], face)] });
    }
    // the arrows say which arm they press: one line
    const arms = lines.filter((l) => l.id in ARROWS);
    if (
      arms.length > 1 &&
      arms.every((l) => l.items[0]?.caps.length === 1 && l.items[0].caps[0]?.name === ARROWS[l.id])
    ) {
      // (the arms are the family's first lines, in their order)
      lines.splice(0, arms.length, {
        id: "navigate",
        label: "Navigate",
        items: arms.flatMap((l) => l.items),
      });
    }
    if (lines.length > 0) families.push(lines);
  }
  const others = names.filter((n, i) => !known.has(n) && names.indexOf(n) === i);
  if (others.length > 0)
    families.push(others.map((k) => ({ id: k, label: keyTitle(k, face), items: [item(k, bindings[k] ?? [], face)] })));
  return families.flatMap((lines, f) => lines.map((l, i) => ({ ...l, split: f > 0 && i === 0 })));
}
