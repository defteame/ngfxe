// SPDX-License-Identifier: MPL-2.0
// The key map at a glance (the menu's Keyboard section): which PC keys press which of this phone's keys, a line per
// phone key in families by where the keys usually are (`./keys.ts`'s list: navigation, soft keys, Call and End, the
// keys over the digits, digits with Star and Hash, the edges' keys, a keyboard's, connectors, then the keys the list
// does not know), each PC key a cap; only keys this phone has. The digits, a keyboard's letters and its digits are a
// line each. `../../features/phone/menu/KeymapSummary.tsx` draws it.

import { reachedOn } from "@ngfxe/core";

import type { Face } from "../../core/types";
import { opensWide } from "./closeUp";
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
  AltRight: "Right Alt",
  ShiftLeft: "Shift",
  ShiftRight: "Right Shift",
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
const DIGITS_BY = [(d: string) => d, (d: string) => `Numpad${d}`];

const RUNS: readonly Run[] = [
  { id: "digits", label: "Digits", title: "Keys", keys: signed("0123456789", (d) => d), by: DIGITS_BY },
  {
    id: "cba",
    label: "Command buttons",
    title: "Command buttons",
    keys: signed("1234", (n) => `cba${n}`),
    by: [(n) => `F${n}`],
  },
  {
    id: "kb-digits",
    label: "Keyboard digits",
    title: "Keyboard",
    keys: signed("0123456789", (d) => `kb-${d}`),
    by: DIGITS_BY,
  },
  {
    id: "kb-letters",
    label: "Letters",
    title: "Keys",
    keys: signed("ABCDEFGHIJKLMNOPQRSTUVWXYZ", (c) => `kb-${c.toLowerCase()}`),
    by: [(c) => c],
  },
];
const RUN_OF = new Map(RUNS.flatMap((run) => run.keys.map(([name]) => [name, run] as const)));

/** The directions of a phone's key that has them, each pressed by its arrow alone in the built-in map: one line. */
interface Arms {
  id: string;
  label: string;
  /** The PC key of each. */
  by: Record<string, string>;
}

const ARMS: readonly Arms[] = [
  { id: "navigate", label: "Navigate", by: { up: "Up", down: "Down", left: "Left", right: "Right" } },
  {
    id: "kb-arrows",
    label: "Arrow keys",
    by: { "kb-up": "Up", "kb-down": "Down", "kb-left": "Left", "kb-right": "Right" },
  },
];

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

/** The families in their order, each its keys' lines (a phone key, its label), a run's where its first key is. */
const FAMILIES: readonly (readonly (readonly [string, string])[])[] = Array.from(
  { length: FAMILY_COUNT },
  (_, family) => {
    const lines = KEYS.filter((k) => familyOf(k.place) === family).map((k): readonly [string, string] => {
      const run = RUN_OF.get(k.name);
      return run ? [run.id, run.label] : [k.name, k.line ?? k.title];
    });
    return lines.filter(([id], i) => lines.findIndex(([other]) => other === id) === i);
  },
);

/** A run's lines: one, or a line for each of its keys (`Run`). */
function runLines(
  run: Run,
  has: (key: string) => boolean,
  bindings: Record<string, string[]>,
  face?: KeyFace,
): Omit<SummaryLine, "split">[] {
  const of = (name: string) => bindings[name] ?? [];
  const have = run.keys.filter(([name]) => has(name));
  const whole = run.by.filter((f) => have.every(([name, sign]) => of(name).includes(f(sign))));
  const alone = have.every(([name, sign]) => of(name).every((k) => whole.some((f) => f(sign) === k)));
  const [first, last] = [have[0]?.[1] ?? "", have.at(-1)?.[1] ?? ""];
  if (whole.length === 0 || have.length < 2 || !alone)
    return have.map(([name]) => ({ id: name, label: keyTitle(name, face), items: [item(name, of(name), face)] }));
  const said = whole.map((f) => `${f(first)}–${f(last)}`).join(", ");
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

/** The keys that stand first in the key map's lines: of a phone that is held sideways open, those a person reaches in its
 *  position `pose` (the open phone's keyboard before the keys on its lid); of any other, no key before another. */
export function firstInReach(face: Face, pose: number | undefined): ((key: string) => boolean) | undefined {
  return opensWide(face) ? reachedOn(face, pose) : undefined;
}

/**
 * The key map as lines: `names` — the phone's keys (its face's) —, `bindings` — each phone key's PC keys, in the key
 * map's words; a key named by `face`'s guide in words of its own is called by them. Keys pressed in step are one line
 * (`Run`), and so are the four directions of a key where each is pressed by its arrow alone (`Arms`). A key the
 * families do not know comes last, a line each. The families with a key that is `reached` (`firstInReach`) go before
 * those with none.
 */
export function keySummary(
  names: readonly string[],
  bindings: Record<string, string[]>,
  face?: KeyFace,
  reached: (key: string) => boolean = () => true,
): SummaryLine[] {
  const has = (k: string) => names.includes(k);
  const known = new Set(KEYS.map((k) => k.name));
  const families: Omit<SummaryLine, "split">[][] = [];
  for (const family of FAMILIES) {
    const lines: Omit<SummaryLine, "split">[] = [];
    for (const [k, label] of family) {
      const run = RUNS.find((r) => r.id === k);
      if (run) lines.push(...runLines(run, has, bindings, face));
      else if (has(k)) lines.push({ id: k, label, items: [item(k, bindings[k] ?? [], face)] });
    }
    // the arrows say which way they press: one line, where the first of them was
    for (const { id, label, by } of ARMS) {
      const arms = lines.filter((l) => l.id in by);
      const own = (l: Omit<SummaryLine, "split">) => {
        const caps = l.items[0]?.caps ?? [];
        return caps.length === 1 && caps[0]?.name === by[l.id];
      };
      if (arms.length < 2 || !arms.every(own)) continue;
      const at = lines.findIndex((l) => l.id in by);
      const rest = lines.filter((l) => !(l.id in by));
      const one = { id, label, items: Object.keys(by).flatMap((k) => arms.find((l) => l.id === k)?.items ?? []) };
      lines.splice(0, lines.length, ...rest.slice(0, at), one, ...rest.slice(at));
    }
    if (lines.length > 0) families.push(lines);
  }
  const others = names.filter((n, i) => !known.has(n) && names.indexOf(n) === i);
  if (others.length > 0)
    families.push(others.map((k) => ({ id: k, label: keyTitle(k, face), items: [item(k, bindings[k] ?? [], face)] })));
  const now = (lines: Omit<SummaryLine, "split">[]) => lines.some((l) => l.items.some((it) => it.keys.some(reached)));
  const ordered = [...families.filter(now), ...families.filter((lines) => !now(lines))];
  return ordered.flatMap((lines, f) => lines.map((l, i) => ({ ...l, split: f > 0 && i === 0 })));
}
