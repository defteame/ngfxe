// SPDX-License-Identifier: MPL-2.0
// The phone close up: its display as large as the stage lets it be, and its keys laid out again round it at a finger's
// size, for a phone held sideways, whose whole picture leaves both too small on a phone's screen. Three arrangements
// are laid out here: the keys drawn (`drawn`), a picture of the phone's own keyboard (`photo`), and the page upright
// with the display across its top (`upright`); the fourth, the whole phone (`whole`), is the stage's own
// (`./presenter.ts`).
//
// `closeUpFacts` reads what a face says of its keys, by their places, never the phone's name; `closeUpLayout` is a pure
// function of those facts and the stage's size. The result is a scene (`./scene.ts`), so fingers, the mouse, the pen
// and a rocked navigation key find their keys here as on the whole phone, and the boxes of what is not the phone's:
// the page's own controls.

import type { Face } from "../../core/types";
import { discPart } from "./drawn";
import { keyInfo, keyPlaces, navPart, placeOrder, type KeyPlace } from "./keys";
import { seenDisplay } from "./layout";
import { PHONE, type Box, type Scene, type Shape } from "./scene";

/** How the phone held sideways is shown. */
export type Arrangement = "drawn" | "photo" | "whole" | "upright";

/** Whether a phone shown in this arrangement is close up; null: a phone that has none. */
export const isCloseUp = (shown: Arrangement | null): boolean => shown !== null && shown !== "whole";

type NavAt = Extract<KeyPlace, { on: "nav" }>["at"];
type Cell = Extract<KeyPlace, { on: "keyboard" }>;

/** What a close up is laid out from: a face's keys in the pose, by where they are. Keys are indices in the face. */
export interface CloseUpFacts {
  readonly pose: number;
  readonly display: { readonly index: number; readonly w: number; readonly h: number; readonly touch: boolean };
  /** The keys whose words the display itself shows along its right edge, from the top. */
  readonly words: readonly number[];
  /** The navigation key's or joystick's parts. */
  readonly nav: readonly { readonly key: number; readonly at: NavAt }[];
  /** The place of the joystick on the keyboard. */
  readonly stick: Cell | null;
  /** The keyboard's top row, which opens the phone's programs. */
  readonly programs: readonly number[];
  /** Of its other keys, those a person needs without typing (`GROUPS`). */
  readonly leave: readonly number[];
  readonly hold: readonly number[];
  readonly go: readonly number[];
  /** The arrow keys, which are not the joystick: left, up, down, right; none where one of them is missing. */
  readonly arrows: readonly number[];
  /** Every key of the keyboard but the top row's. */
  readonly cells: readonly { readonly key: number; readonly name: string; readonly cell: Cell }[];
  /** The keys beside a display with no keyboard under it, and those on the phone's edges. */
  readonly left: readonly number[];
  readonly right: readonly number[];
  readonly edges: readonly number[];
  /** The one of these that switches the phone off and on: beside the others on a computer alone. */
  readonly power: readonly number[];
}

/** The keys that go with the programs' where no letter is wanted: out of a menu and into it, those held with another,
 *  on to the next field and into it. */
const GROUPS = {
  leave: ["kb-esc", "kb-menu"],
  hold: ["kb-func", "kb-lshift"],
  go: ["kb-tab", "kb-enter"],
} as const;
const ARROWS = ["kb-left", "kb-up", "kb-down", "kb-right"];

/** The share of the display's width its words for the keys beside it take: 85 of 640 pixels.
 *  A fact of the phone's software; until its face says it, the one phone that has such words gives it. */
export const WORDS = 85 / 640;

/** A display at least this many times as wide as high is worth the close up. */
const WIDE = 1.5;

/** What `face` says of its keys in `pose`, or null where the phone is not held sideways in it before a wide display. */
export function closeUpFacts(face: Face, pose: number): CloseUpFacts | null {
  const at = face.poses[pose];
  const index = seenDisplay(face, pose);
  const display = index === null ? undefined : face.displays[index];
  if (at?.hold !== "right" || index !== 0 || display === undefined || display.w < WIDE * display.h) return null;
  const places = keyPlaces(face);
  const keys = at.keys
    .flatMap((key) => {
      const place = places[key];
      return place === null || place === undefined ? [] : [{ key, place, name: face.names[key] ?? "" }];
    })
    .sort((a, b) => placeOrder(a.place) - placeOrder(b.place));
  const board = keys.flatMap(({ key, place, name }) =>
    place.on === "keyboard" && place.part === undefined ? [{ key, name, cell: place }] : [],
  );
  const first = Math.min(...board.map((k) => k.cell.row));
  const beside = (side: "left" | "right") =>
    keys.filter(({ place }) => place.on === "display" && place.side === side).map((k) => k.key);
  const worded = display.touch !== true && board.length > 0;
  const named = (list: readonly string[]) =>
    list.flatMap((name) => keys.filter((k) => k.name === name).map((k) => k.key));
  // the phone's own power key is the page's: one that ends its run is no key to lie beside the others
  const ends = (key: number) => face.functions[key]?.includes("power") === true;
  const arrows = named(ARROWS);
  return {
    pose,
    display: { index, w: display.w, h: display.h, touch: display.touch === true },
    words: worded ? beside("right") : [],
    nav: keys.flatMap(({ key, place }) => {
      const part = navPart(place);
      return part === undefined ? [] : [{ key, at: part }];
    }),
    stick: keys.flatMap(({ place }) => (place.on === "keyboard" && place.part !== undefined ? [place] : []))[0] ?? null,
    programs: board.filter((k) => k.cell.row === first).map((k) => k.key),
    leave: named(GROUPS.leave),
    hold: named(GROUPS.hold),
    go: named(GROUPS.go),
    arrows: arrows.length === ARROWS.length ? arrows : [],
    cells: board.filter((k) => k.cell.row !== first),
    left: beside("left"),
    right: worded ? [] : beside("right"),
    edges: keys.filter(({ key, place }) => place.on === "edge" && !ends(key)).map((k) => k.key),
    power: keys.filter(({ key, place }) => place.on === "edge" && ends(key)).map((k) => k.key),
  };
}

const sideways = new WeakMap<Face, boolean>();

/** Whether a phone has such a pose: the page's words for its controls are the same in all of its poses. */
export function opensWide(face: Face): boolean {
  let wide = sideways.get(face);
  if (wide === undefined) {
    wide = face.poses.some((_, pose) => closeUpFacts(face, pose) !== null);
    sideways.set(face, wide);
  }
  return wide;
}

/** The page's own controls that may stand in a close up. */
export type Tool = "view" | "app" | "lid" | "letters";

/** What a close up is asked for. */
export interface CloseUpAsk {
  /** The stage, CSS pixels. */
  readonly w: number;
  readonly h: number;
  readonly dpr: number;
  readonly arrangement: Exclude<Arrangement, "whole">;
  /** The keyboard's letters in place of the keys for getting about, where the stage has no room for both. */
  readonly letters: boolean;
  /** The keyboard's picture; null: none. */
  readonly photo: CloseUpPhoto | null;
  /** The controls that stand in it; none where the page's bars have them. */
  readonly tools: readonly Tool[];
  /** A mouse's page: the display as large as it may be, the keys in what is left under it. */
  readonly mouse: boolean;
  /** A computer's full screen: the display as wide or as high as the screen, the keys in what is left under it. */
  readonly bare: boolean;
}

/** A picture of the keyboard: how many times as wide as high, and its keys' outlines on it, in shares of its width and
 *  height. */
export interface CloseUpPhoto {
  readonly wide: number;
  readonly keys: readonly { readonly key: number; readonly ring: readonly (readonly [number, number])[] }[];
}

/** One of the phone's keys in a close up: `cap` a drawn key, `word` the part of the display that says what it does,
 *  `button` the key beside that part, `copy` a drawn key with a copy of it, `arm` and `centre` a five-way key's, `photo`
 *  a place on the keyboard's picture. */
export interface CloseUpKey {
  readonly key: number;
  readonly look: "cap" | "word" | "button" | "copy" | "arm" | "centre" | "photo";
  readonly shape: Shape;
  /** Of a word or its copy: the part of the display, its own pixels. */
  readonly part?: Box;
  readonly at?: NavAt;
}

export interface CloseUpLayout {
  readonly arrangement: Exclude<Arrangement, "whole">;
  readonly w: number;
  readonly h: number;
  readonly display: Box;
  readonly keys: readonly CloseUpKey[];
  readonly discs: readonly { readonly cx: number; readonly cy: number; readonly r: number; readonly centre: number }[];
  readonly tools: readonly { readonly id: Tool; readonly box: Box; readonly line: boolean }[];
  /** The keyboard's picture. */
  readonly photo: Box | null;
}

/** The least width of a window two of whose sides a keyboard's rows go into upright, CSS pixels. */
const NARROW_WINDOW = 500;

/** The arrangement a stage shows of the one chosen: the upright page needs a stage that stands, and a narrow one that
 *  stands (a computer's small window, which is never turned) has room for nothing else close up. */
export function arrangementOn(
  chosen: Exclude<Arrangement, "whole">,
  stage: { readonly w: number; readonly h: number },
): Exclude<Arrangement, "whole"> {
  const stands = stage.h > stage.w && stage.w < NARROW_WINDOW;
  if (stands) return "upright";
  return chosen === "upright" ? "drawn" : chosen;
}

/** The gap between two keys, and the width of the controls' column, CSS pixels. */
const G = 4;
/** What stays free at both ends of a phone held sideways. */
const END = 6;
/** What a group of keys is further apart from the next. */
const GROUP = 12;
const RAIL = 56;
/** The keys held with another one, and how much further from the next key each of the two stands. */
const HELD = new Set(["kb-lshift", "kb-func"]);
const OFF = 3;
/** The pitch of a row of letters: as low as a finger can bear, what it should be (6 mm), and the most it is given. */
const ROW_LEAST = 29;
const ROW = 36;
const ROW_MOST = 58;
/** The programs' row over the letters, and over the other keys. */
const PROGRAMS_LOW = 29;
const PROGRAMS = 56;
/** The buttons beside the display's words: their least and greatest width. */
const BUTTON = 56;
const BUTTON_MOST = 84;
/** The display's share of the stage's width under which the rows give way to it. */
const SHARE = 0.75;
/** What it is given on a longer stage while a row is no lower than this. */
const SHARE_LONG = 0.85;
const ROW_LONG = 32;

const rect = (x: number, y: number, w: number, h: number): Shape => ({
  rect: { x, y, w: Math.max(0, w), h: Math.max(0, h) },
});

/** A close up being laid out. */
class Sheet {
  readonly keys: CloseUpKey[] = [];
  readonly discs: { cx: number; cy: number; r: number; centre: number }[] = [];
  readonly tools: { id: Tool; box: Box; line: boolean }[] = [];
  photo: Box | null = null;

  readonly facts: CloseUpFacts;

  constructor(facts: CloseUpFacts) {
    this.facts = facts;
  }

  cap(key: number | undefined, x: number, y: number, w: number, h: number): void {
    if (key !== undefined) this.keys.push({ key, look: "cap", shape: rect(x, y, w, h) });
  }

  /** Keys in `cols` columns, row by row. */
  grid(keys: readonly number[], cols: number, x: number, y: number, w: number, h: number): void {
    const rows = Math.ceil(keys.length / cols);
    const [kw, kh] = [(w - (cols - 1) * G) / cols, (h - (rows - 1) * G) / rows];
    keys.forEach((key, i) => {
      this.cap(key, x + (i % cols) * (kw + G), y + Math.floor(i / cols) * (kh + G), kw, kh);
    });
  }

  /** Groups of keys in one row, a wider gap between two of them; those of the first group `first` times as wide as the
   *  others. */
  groups(groups: readonly (readonly number[])[], first: number, x: number, y: number, w: number, h: number): void {
    const some = groups.filter((g) => g.length > 0);
    const n = some.reduce((s, g) => s + g.length, 0);
    const units = n + (some[0]?.length ?? 0) * (first - 1);
    const u = (w - (n - 1) * G - (some.length - 1) * GROUP) / units;
    let at = x;
    some.forEach((group, i) => {
      for (const key of group) {
        const kw = i === 0 ? first * u : u;
        this.cap(key, at, y, kw, h);
        at += kw + G;
      }
      at += GROUP;
    });
  }

  /** Keys in one row, each as wide as its name asks for: all of them are read at one size. */
  worded(keys: readonly number[], names: readonly string[], x: number, y: number, w: number, h: number): void {
    const least = 7;
    const letters = keys.map((k) => Math.max(4, keyInfo(names[k] ?? "")?.label.length ?? 0));
    const each = (w - (keys.length - 1) * G - keys.length * least) / letters.reduce((s, n) => s + n, 0);
    let at = x;
    keys.forEach((key, i) => {
      const kw = least + (letters[i] ?? 0) * each;
      this.cap(key, at, y, kw, h);
      at += kw + G;
    });
  }

  /** The five-way key as a disc in the middle of a box. */
  disc(x: number, y: number, w: number, h: number): void {
    const r = Math.min(w, h) / 2;
    const d = { cx: x + w / 2, cy: y + h / 2, r, centre: r * 0.38 };
    this.discs.push(d);
    // the middle first: the arms' areas end at it
    const order = [...this.facts.nav].sort((a, b) => Number(b.at === "centre") - Number(a.at === "centre"));
    for (const { key, at } of order)
      this.keys.push({ key, look: at === "centre" ? "centre" : "arm", shape: discPart(at, d, 0), at });
  }

  /** The arrow keys as on every keyboard: up over down, left and right beside it. */
  arrows(x: number, y: number, w: number, h: number): void {
    const [left, up, down, right] = this.facts.arrows;
    const [kw, kh] = [(w - 2 * G) / 3, (h - G) / 2];
    this.cap(up, x + kw + G, y, kw, kh);
    [left, down, right].forEach((key, i) => {
      this.cap(key, x + i * (kw + G), y + kh + G, kw, kh);
    });
  }

  /** All the keys of a phone with a five-way key in one row: those beside its display, those for a call and the other
   *  edges' in pairs over each other, and the five-way key's as arrow keys with its middle at their right. */
  lined(keys: readonly number[], edges: readonly number[], x: number, y: number, w: number, h: number): void {
    const half = Math.ceil(edges.length / 2);
    const nav = (at: NavAt) => this.facts.nav.filter((k) => k.at === at).map((k) => k.key);
    // the one that takes a call over the one that ends it (`inCallOrder`: the first and the last)
    const pairs = Array.from({ length: half }, (_, i) =>
      [edges[i], edges[edges.length - 1 - i]].filter((k, j, all) => all.indexOf(k) === j),
    );
    const groups = [
      keys.map((k) => [k]),
      pairs,
      [nav("left"), [...nav("up"), ...nav("down")], nav("right"), nav("centre")],
    ];
    const n = groups.reduce((s, g) => s + g.length, 0);
    const u = (w - (n - 1) * G - (groups.length - 1) * G) / n;
    let at = x;
    for (const group of groups) {
      for (const column of group) {
        this.grid(
          column.filter((k) => k !== undefined),
          1,
          at,
          y,
          u,
          h,
        );
        at += u + G;
      }
      at += G;
    }
  }

  /** The page's controls in a column, the one that changes the keys a key at its foot. */
  column(tools: readonly Tool[], x: number, y: number, w: number, h: number): void {
    const n = tools.length;
    const last = tools.includes("letters") ? 1.25 : 1;
    const each = Math.min(ROW_MOST, h / (n - 1 + last));
    let at = y + h - each * (n - 1 + last);
    for (const id of tools) {
      const tall = id === "letters" ? each * last : each;
      this.tools.push({ id, box: { x, y: at, w, h: tall - (id === "letters" ? 0 : 1) }, line: false });
      at += tall;
    }
  }

  /** The page's controls in a row. */
  row(tools: readonly Tool[], x: number, y: number, w: number, h: number): void {
    const each = w / tools.length;
    tools.forEach((id, i) => {
      this.tools.push({ id, box: { x: x + i * each, y, w: each - G, h }, line: false });
    });
  }

  /** The keyboard's rows as the phone has them, from side to side of a box. */
  board(x: number, y: number, w: number, h: number, apart = OFF): void {
    const { cells, stick } = this.facts;
    const all = cells.map((c) => c.cell);
    const across = Math.max(...all.map((c) => c.start + c.width));
    const top = Math.min(...all.map((c) => c.row));
    const rows = Math.max(...all.map((c) => c.row + c.rows)) - top;
    const [u, v] = [(w + G) / across, (h + G) / rows];
    // a key held with another stands off from the one after it: a finger that slips writes no sign
    const held = cells.filter((c) => HELD.has(c.name));
    for (const { key, name, cell } of cells) {
      const after = held.some(
        (c) => c.cell.row === cell.row && Math.abs(c.cell.start + c.cell.width - cell.start) < 0.01,
      );
      const [from, to] = [after && !HELD.has(name) ? apart : 0, HELD.has(name) ? apart : 0];
      this.cap(
        key,
        x + cell.start * u + from,
        y + (cell.row - top) * v,
        cell.width * u - G - from - to,
        cell.rows * v - G,
      );
    }
    if (stick !== null)
      this.disc(x + stick.start * u, y + (stick.row - top) * v, stick.width * u - G, stick.rows * v - G);
  }

  /** The words' places on the display, a share of its width at the right, an equal part of its height each; and a
   *  button beside each, `beside` wide (0: none). */
  words(d: Box, beside: number): void {
    const { words, display } = this.facts;
    const h = d.h / words.length;
    words.forEach((key, i) => {
      const y = d.y + i * h;
      this.keys.push({
        key,
        look: "word",
        shape: rect(d.x + d.w * (1 - WORDS), y, d.w * WORDS, h),
        part: wordPart(display, i, words.length),
      });
      if (beside > 0)
        this.keys.push({ key, look: "button", shape: rect(d.x + d.w + G, y + G / 2, beside - 2 * G, h - G) });
    });
  }

  /** The keys for getting about without a letter, two rows high: out and into a menu, those held with another, the
   *  arrow keys, on and into, and the five-way key at the right. */
  about(x: number, y: number, w: number, h: number): void {
    const { leave, hold, go, arrows } = this.facts;
    const p = Math.min(h, w * 0.27);
    const parts = [
      {
        wide: 1.25,
        put: (at: number, wide: number) => {
          this.grid(leave, 1, at, y, wide, h);
        },
      },
      {
        wide: 1,
        put: (at: number, wide: number) => {
          this.grid(hold, 1, at, y, wide, h);
        },
      },
      ...(arrows.length > 0
        ? [
            {
              wide: 3,
              put: (at: number, wide: number) => {
                this.arrows(at, y, wide, h);
              },
            },
          ]
        : []),
      {
        wide: 1.25,
        put: (at: number, wide: number) => {
          this.grid(go, 1, at, y, wide, h);
        },
      },
    ];
    const gap = 2 * G;
    const u = (w - p - parts.length * gap) / parts.reduce((s, q) => s + q.wide, 0);
    let at = x;
    for (const { wide, put } of parts) {
      put(at, wide * u);
      at += wide * u + gap;
    }
    this.disc(x + w - p, y + (h - p) / 2, p, p);
  }
}

/** The keyboard's letters on an upright page: rows of ten, as on a phone of today, each key a share of them wide.
 *  Those of its signs that fit are in the row over the digits. */
const NARROW: readonly (readonly (readonly [string, number])[])[] = [
  [
    ["tab", 1.5],
    ["caps", 1.5],
    ["equals", 1.75],
    ["hash", 1.75],
    ["semicolon", 1.75],
    ["slash", 1.75],
  ],
  Array.from("1234567890", (c) => [c, 1] as const),
  Array.from("qwertyuiop", (c) => [c, 1] as const),
  Array.from("asdfghjkl'", (c) => [c === "'" ? "quote" : c, 1] as const),
  [["lshift", 1.5], ...Array.from("zxcvbnm", (c) => [c, 1] as const), ["backspace", 1.5]],
  [
    ["ctrl", 1.25],
    ["func", 1.25],
    ["comma", 1],
    ["space", 3],
    ["fullstop", 1],
    ["enter", 2.5],
  ],
];

const wordPart = (display: { w: number; h: number }, i: number, n: number): Box => ({
  x: Math.round(display.w * (1 - WORDS)),
  y: (display.h / n) * i,
  w: Math.round(display.w * WORDS),
  h: display.h / n,
});

/** The keys on the edges with the one that takes a call first and the one that ends it last. */
export function inCallOrder(face: Pick<Face, "names">, edges: readonly number[]): number[] {
  const rank = (k: number) => {
    const mark = keyInfo(face.names[k] ?? "")?.mark;
    return mark === "call" ? 0 : mark === "end" ? 2 : 1;
  };
  return [...edges].sort((a, b) => rank(a) - rank(b));
}

/** The close up of a phone with these facts on a stage. */
export function closeUpLayout(face: Pick<Face, "names">, facts: CloseUpFacts, ask: CloseUpAsk): CloseUpLayout {
  const sheet = new Sheet(facts);
  const done = (display: Box): CloseUpLayout => ({
    arrangement: ask.arrangement,
    w: ask.w,
    h: ask.h,
    display,
    keys: sheet.keys,
    discs: sheet.discs,
    tools: sheet.tools,
    photo: sheet.photo,
  });
  const board = facts.cells.length > 0;
  if (ask.arrangement === "upright") return (board ? uprightBoard : uprightPad)(face, sheet, ask, done);
  if (ask.mouse) return large(face, sheet, ask, done);
  // held sideways nothing touches the glass's ends: laid out on a stage that much narrower, in the middle of the whole
  const within = (board ? wideBoard : widePad)(face, sheet, { ...ask, w: ask.w - 2 * END }, done);
  return moved(within, END);
}

/** A shape `by` further right. */
function shifted(shape: Shape, by: number): Shape {
  if ("rect" in shape) return { ...shape, rect: { ...shape.rect, x: shape.rect.x + by } };
  if ("ellipse" in shape) return { ellipse: { ...shape.ellipse, x: shape.ellipse.x + by } };
  return { polygon: shape.polygon.map(([x, y]) => [x + by, y]) };
}

/** The layout in the middle of a stage `by` wider at both sides. */
function moved(layout: CloseUpLayout, by: number): CloseUpLayout {
  const box = (b: Box): Box => ({ ...b, x: b.x + by });
  return {
    ...layout,
    display: box(layout.display),
    keys: layout.keys.map((k) => ({ ...k, shape: shifted(k.shape, by) })),
    discs: layout.discs.map((d) => ({ ...d, cx: d.cx + by })),
    tools: layout.tools.map((t) => ({ ...t, box: box(t.box) })),
    photo: layout.photo === null ? null : box(layout.photo),
  };
}

type Names = Pick<Face, "names">;

/** How many rows the keyboard has under the programs' keys. */
const boardRows = ({ cells }: CloseUpFacts): number =>
  Math.max(...cells.map((c) => c.cell.row + c.cell.rows)) - Math.min(...cells.map((c) => c.cell.row));

type Done = (display: Box) => CloseUpLayout;

/** A length on whole device pixels. */
const whole = (n: number, dpr: number) => Math.floor(n * dpr) / dpr;

/** How a stage sideways is shared between the display and the keys under it. */
interface Split {
  dw: number;
  /** The pitch of a row of letters. */
  row: number;
  /** The programs' keys in two columns beside the display, not in a row under it. */
  beside: boolean;
}

/** The two columns of the programs' keys beside a display: their width with the gap after it. */
const COLUMNS = 2 * 52 + 2 * G;

/** The largest display over `rows` of letters: these 6 mm high where that leaves it three quarters of the stage's
 *  width (`SHARE_LONG`), else as low as it needs, the programs' keys over them or, on a low stage, beside the display. */
function split(ask: CloseUpAsk, wide: number, rows: number): Split {
  const { w: W, h: H } = ask;
  const at = (row: number, beside: boolean) => ({
    row,
    beside,
    dw: Math.min((H - rows * row - (beside ? 0 : PROGRAMS_LOW + G) - G) * wide, W - BUTTON - (beside ? COLUMNS : 0)),
  });
  let best = at(ROW_LEAST, false);
  for (let row = ROW; row >= ROW_LEAST; row--) {
    const [under, beside] = [at(row, false), at(row, true)];
    // beside it only where that is plainly larger: under it each key is wider
    best = beside.dw > under.dw * 1.03 ? beside : under;
    if (best.dw >= (row > ROW_LONG ? SHARE_LONG : SHARE) * W) break;
  }
  return best;
}

/** A phone with a keyboard, sideways: the display with its words' buttons over the keys. */
function wideBoard(_: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr, tools } = ask;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const n = boardRows(facts);
  const photo = ask.arrangement === "photo" ? ask.photo : null;
  const rail = tools.length > 0 ? RAIL + G : 0;
  let s: Split;
  let low: number;
  if (photo !== null) {
    // the picture as wide as the stage lets it be, over half of its height at least
    const most = (W - BUTTON) / wide;
    low = Math.min((W - rail - G) / photo.wide, Math.max(H - most - 2 * G, H * 0.51));
    s = { dw: Math.min(W - BUTTON, (H - low - 2 * G) * wide), row: 0, beside: false };
  } else {
    s = split(ask, wide, n);
    const over = s.beside ? 0 : PROGRAMS_LOW + G;
    const room = H - s.dw / wide - G - over;
    s.row = Math.min(ROW_MOST, room / n);
    low = s.row * n + over;
  }
  const dw = whole(s.dw, dpr);
  const dh = dw / wide;
  // a stage with room to spare keeps display and keys together, in its middle
  const spare = Math.max(0, H - dh - G - low);
  const top = tools.length > 0 && spare < 60 ? 0 : spare / 2;
  const left = s.beside ? COLUMNS : 0;
  const beside = Math.min(BUTTON_MOST, W - left - dw);
  const x0 = Math.max(0, (W - left - dw - beside) / 2);
  const d = { x: Math.round((x0 + left) * dpr) / dpr, y: Math.round(top * dpr) / dpr, w: dw, h: dh };
  sheet.words(d, beside);
  const y = d.y + dh + G;
  const h = Math.min(low, H - y);
  // a stage with room for a finger's keys in every row has all of them: the letters' own rows hold the others too
  const both = photo === null && !s.beside && s.row >= 44;
  const shown = both || photo !== null ? tools.filter((t) => t !== "letters") : tools;
  if (rail > 0) sheet.column(shown, 0, y, RAIL, h - 1);
  if (photo !== null) {
    const pw = h * photo.wide;
    const box = { x: rail + Math.max(0, (W - rail - pw) / 2), y, w: pw, h };
    sheet.photo = box;
    for (const { key, ring } of photo.keys)
      sheet.keys.push({
        key,
        look: "photo",
        shape: { polygon: ring.map(([px, py]) => [box.x + px * box.w, box.y + py * box.h]) },
      });
    return done(d);
  }
  // no wider than the keys are high: a letter's key on a large stage
  const most = both ? Math.min(W - rail, s.row * 13 * 1.35) : W - rail;
  const x = rail + (W - rail - most) / 2;
  const w = most - (rail > 0 ? 2 : 0);
  if (s.beside) sheet.grid(facts.programs, 2, d.x - left, d.y, left - 2 * G, dh);
  const letters = ask.letters || both;
  let ry = y;
  if (!s.beside) {
    const ph = both ? Math.min(PROGRAMS, s.row) : letters ? PROGRAMS_LOW : Math.min(PROGRAMS, h * 0.3);
    sheet.grid(facts.programs, facts.programs.length, x, ry, w, ph);
    ry += ph + G;
  }
  const rest = y + h - ry - 1;
  if (letters) sheet.board(x, ry, w, rest);
  else sheet.about(x, ry, w, rest);
  return done(d);
}

/** The size a computer's window draws a display at: a whole number of the screen's pixels a pixel of its own, or as
 *  large as there is room, drawn at the next whole step and shown smaller, where that is a twentieth more; `fill`, as
 *  large as there is room in any case. */
function sized(
  own: { w: number; h: number },
  most: { w: number; h: number },
  dpr: number,
  fill: boolean,
): { w: number; h: number } {
  const fits = Math.min((most.w * dpr) / own.w, (most.h * dpr) / own.h);
  const step = Math.floor(fits + 0.001);
  const times = fits < 1 || fits > step * (fill ? 1.02 : 1.05) ? fits : step;
  return { w: (own.w * times) / dpr, h: (own.h * times) / dpr };
}

/** The rows of letters under a computer's display: the pitch a mouse needs, and the most they are given; the rows of the
 *  keys for getting about, and the width under which the programs' have one of their own. */
const MOUSE_ROW = 36;
const MOUSE_ROW_MOST = 76;
const LOW = 38;
const LOW_MOST = 48;
const TWO_ROWS = 1180;

/** A computer's window: the display as large as it may be, and under it, as wide as it is with the buttons beside its
 *  words, the phone's keyboard; where the room it leaves is less, the programs' keys and those for getting about, in two
 *  rows or one. The display gives way to these alone. */
function large(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr } = ask;
  const { facts } = sheet;
  const pad = ask.bare ? 0 : 12;
  const button = facts.words.length > 0 && !ask.bare ? BUTTON : 0;
  const rows = facts.cells.length === 0 ? 0 : boardRows(facts);
  const narrow = rows > 0 && W < TWO_ROWS;
  // over the display, between it and its keys, and under them: a full screen's display begins at the glass
  const gaps = pad + 2 * 12;
  const most = { w: W - 2 * pad - button, h: H - gaps - (narrow ? 2 * LOW + G : LOW_MOST) };
  const s = sized(facts.display, most, dpr, ask.bare);
  const under = H - s.h - gaps;
  const pitch = Math.min(MOUSE_ROW_MOST, (under + G) / (rows + 1));
  const all = rows > 0 && pitch >= MOUSE_ROW;
  const two = rows > 0 && !all && (narrow || under >= 2 * LOW + G);
  const low = Math.min(LOW_MOST, two ? (under - G) / 2 : under);
  const foot = all ? (rows + 1) * pitch - G : two ? 2 * low + G : low;
  const spare = H - s.h - foot - 12 - (ask.bare ? 12 : 0);
  const at = (n: number) => Math.round(n * dpr) / dpr;
  const x = at((W - s.w - button) / 2);
  const y = at(Math.max(pad, spare / 2));
  const d = { x, y, ...s };
  sheet.words(d, button);
  // from the display's edge to that of the buttons beside it
  const w = Math.min(s.w + (button === 0 ? 0 : button - G), W - 24);
  const [kx, ky] = [button === 0 ? (W - w) / 2 : x, y + s.h + 12];
  const arms = (["left", "up", "down", "right", "centre"] as const).flatMap((p) =>
    facts.nav.filter((k) => k.at === p).map((k) => k.key),
  );
  if (rows === 0) {
    sheet.groups(
      [[...facts.left, ...facts.right], arms, [...inCallOrder(face, facts.edges), ...facts.power]],
      1,
      kx,
      ky,
      w,
      low,
    );
    return done(d);
  }
  const { programs } = facts;
  if (all) {
    sheet.grid(programs, programs.length, kx, ky, w, pitch - G);
    // a mouse hits what it points at: every key on one grid
    sheet.board(kx, ky + pitch, w, foot - pitch, 0);
    return done(d);
  }
  const cell = (name: string) => facts.cells.filter((c) => c.name === `kb-${name}`).map((c) => c.key);
  const middle = facts.nav.filter((k) => k.at === "centre").map((k) => k.key);
  const others = [
    [...facts.leave, ...cell("func"), ...cell("ctrl")],
    [...facts.arrows, ...middle],
    [...cell("tab"), ...cell("backspace"), ...cell("enter")],
  ];
  if (two) {
    sheet.grid(programs, programs.length, kx, ky, w, low);
    sheet.groups(others, 1, kx, ky + low + G, w, low);
  } else sheet.groups([programs, ...others], 1.6, kx, ky, w, low);
  return done(d);
}

/** The height of the keys with the display's words on an upright page, of the page's own controls at its foot, and of
 *  the row with the five-way key. */
const WORD_KEY = 50;
/** The height a row of letters is given before the five-way key over them takes more than its least. */
const LETTERS_ROW = 32;
const RING_LEAST = 60;
const FOOT = 50;
const ABOUT = 138;

/** A phone with a keyboard on an upright page: the display across the top, its words again on keys under it, then the
 *  five-way key between the ways out of a menu and the arrow keys, always at the same places; the rest under them. */
function uprightBoard(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr, tools } = ask;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const dw = whole(W, dpr);
  const d = { x: 0, y: 0, w: dw, h: dw / wide };
  const x = 3;
  const w = W - 6;
  let y = d.h + G;
  const n = facts.words.length;
  const kw = (w - (n - 1) * G) / n;
  const kh = Math.min(WORD_KEY, H * 0.09);
  facts.words.forEach((key, i) => {
    sheet.keys.push({
      key,
      look: "copy",
      shape: rect(x + i * (kw + G), y, kw, kh),
      part: wordPart(facts.display, i, n),
    });
  });
  y += kh + 2 * G;
  const foot = tools.length > 0 ? FOOT : 0;
  const end = H - (foot > 0 ? foot + G : 2);
  // on a low page the letters' rows come first
  const over = end - y - 4 * G - PROGRAMS_LOW - NARROW.length * LETTERS_ROW;
  const p = Math.min(ABOUT, w * 0.38, ask.letters ? Math.max(RING_LEAST, over) : ABOUT);
  const side = w * 0.165;
  // one hand's arrows beside its five-way key, the ways out at the far side
  sheet.grid(facts.leave, 1, x, y, side, p);
  sheet.arrows(x + side + 2 * G, y, w - p - side - 4 * G, p);
  sheet.disc(x + w - p, y, p, p);
  y += p + 2 * G;
  const h = end - y;
  if (ask.letters) {
    sheet.worded(facts.programs, face.names, x, y, w, PROGRAMS_LOW + G);
    narrow(sheet, x, y + PROGRAMS_LOW + 2 * G, w, h - PROGRAMS_LOW - 2 * G);
  } else {
    const more = [...facts.hold, ...facts.go];
    const mh = Math.min(ROW_MOST, h * 0.26);
    sheet.grid(more, more.length, x, y, w, mh);
    sheet.grid(facts.programs, 4, x, y + mh + 2 * G, w, Math.min(h - mh - 2 * G, 2 * 96));
  }
  if (foot > 0) sheet.row(tools, x, H - foot - 1, w + G, foot);
  return done(d);
}

/** The letters in rows of ten. */
function narrow(sheet: Sheet, x: number, y: number, w: number, h: number): void {
  const u = (w + G) / 10;
  const v = Math.min(ROW_MOST, (h + G) / NARROW.length);
  NARROW.forEach((row, j) => {
    let at = 0;
    for (const [name, wide] of row) {
      const key = sheet.facts.cells.find((c) => c.name === `kb-${name}`)?.key;
      sheet.cap(key, x + at * u, y + j * v, wide * u - G, v - G);
      at += wide;
    }
  });
}

/** The least width of the five-way key beside or under a wide display, and of the column it stands in; the least height
 *  of a row of keys under that display. */
const RING = 110;
/** The least it is given under the display, over which the display is larger. */
const RING_LOW = 96;
const RING_MOST = 200;
const UNDER = 62;

/** A phone with a wide display and no keyboard, sideways: the five-way key at the right, at the page's foot, whatever the
 *  stage's shape. Its other keys stand beside it under the display; on a longer stage the display goes past the
 *  five-way key, which has a column of its own with the keys over it. */
function widePad(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr, tools } = ask;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const n = tools.length;
  const at = (v: number) => Math.round(v * dpr) / dpr;
  const edges = inCallOrder(face, facts.edges);
  const keys = [...facts.left, ...facts.right];
  const under = Math.min(W, wide * (H - RING_LOW - 3 * G));
  const beside = Math.min(W - RING - 3 * G, wide * H);
  // the display comes first: where a five-way key takes much of it, every key stands in one row under it
  const over = Math.min(W, wide * (H - UNDER - 2 * G));
  if (over > Math.max(under, beside) * 1.08) {
    const dw = whole(over, dpr);
    const dh = dw / wide;
    const d = { x: at((W - dw) / 2), y: 0, w: dw, h: dh };
    const y = dh + G;
    const h = H - y - G / 2;
    const tw = 46 * n;
    if (n > 0) sheet.row(tools, 0, y, tw + G, h);
    sheet.lined(keys, edges, n > 0 ? tw + 2 * G : 0, y, W - (n > 0 ? tw + 2 * G : 0), h);
    return done(d);
  }
  if (under >= beside * 0.97) {
    const dw = whole(under, dpr);
    const dh = dw / wide;
    const h = Math.min(H - dh - 2 * G, RING_MOST);
    const top = n > 0 ? 0 : Math.max(0, (H - dh - h - G) / 2);
    const d = { x: at((W - dw) / 2), y: at(top), w: dw, h: dh };
    // the keys at the page's foot, where the thumbs are
    const y = n > 0 ? H - h - G / 2 : d.y + dh + G;
    if (n > 0) sheet.column(tools, 0, y, RAIL, h);
    const from = n > 0 ? RAIL + G : d.x;
    const w = (n > 0 ? W - from : Math.min(W - from, Math.max(dw, 560))) - G;
    sheet.disc(from + w - h, y, h, h);
    const rest = [...keys, ...edges];
    sheet.grid(rest, Math.ceil(rest.length / 2), from, y, w - h - 2 * G, h);
    return done(d);
  }
  const dw = whole(beside, dpr);
  const dh = dw / wide;
  const spare = H - dh;
  const p = Math.min(W - dw - 3 * G, RING_MOST);
  const corner = spare >= UNDER + G;
  const x = W - p - G;
  const d = { x: at(Math.max(0, (W - dw - p - 3 * G) / 2)), y: at(corner ? 0 : spare / 2), w: dw, h: dh };
  sheet.disc(x, H - p - G / 2, p, p);
  const above = H - p - 2 * G;
  if (corner) {
    // the keys for a call over the five-way key with the last of those at the display's right; the others under it
    const last = keys.pop();
    const four = [...edges, ...(last === undefined ? [] : [last])];
    sheet.grid(four, 1, x, G / 2, p, above - G / 2);
    const y = dh + G;
    const h = H - y - G / 2;
    const low = h < 2 * 40;
    const tw = n === 0 ? 0 : low ? 48 * n : RAIL;
    if (n > 0 && low) sheet.row(tools, 0, y, tw + G, h);
    else if (n > 0) sheet.column(tools, 0, y, tw, h);
    const kx = tw > 0 ? tw + G : 0;
    sheet.grid(keys, low ? keys.length : Math.ceil(keys.length / 2), kx, y, W - p - 3 * G - kx, h);
    return done(d);
  }
  const foot = n > 0 ? 44 : 0;
  const two = [...keys, ...edges];
  if (n > 0) sheet.row(tools, x, G / 2, p + G, foot);
  sheet.grid(two, 2, x, foot + G, p, above - foot - G);
  return done(d);
}

/** The same phone on an upright page: the display across the top, the keys beside it under it, two in a row where the
 *  page is high enough, the five-way key between those for a call at the foot. */
function uprightPad(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr, tools } = ask;
  const { facts } = sheet;
  const dw = whole(W, dpr);
  const d = { x: 0, y: 0, w: dw, h: (dw * facts.display.h) / facts.display.w };
  const x = 3;
  const w = W - 6;
  const foot = tools.length > 0 ? FOOT : 0;
  const start = d.h + 2 * G;
  const end = H - (foot > 0 ? foot + G : 2);
  const edges = inCallOrder(face, facts.edges);
  const half = Math.ceil(edges.length / 2);
  const [one, two] = [edges.slice(0, half), edges.slice(half)];
  // beside the five-way key as many at its right as at its left: the last of the keys at the display's right comes
  // down to where the phone has it
  const right = [...facts.right];
  while (two.length < one.length && right.length > 0) two.push(...right.splice(-1));
  const keys = [...facts.left, ...right];
  const p = Math.min((end - start) * 0.5, w * 0.48, 210);
  const rows = end - start - p - 2 * G >= 2 * 52 ? 2 : 1;
  const kh = Math.min(end - start - p - 2 * G, rows * 96);
  const side = (w - p - 4 * G) / 2;
  let y = start + Math.max(0, (end - start - kh - p - 2 * G) / 2);
  sheet.grid(keys, Math.ceil(keys.length / rows), x, y, w, kh);
  y += kh + 2 * G;
  sheet.grid(one, 1, x, y, side, p);
  sheet.disc(x + side + 2 * G, y, p, p);
  sheet.grid(two, 1, x + w - side, y, side, p);
  if (foot > 0) sheet.row(tools, x, H - foot - 1, w + G, foot);
  return done(d);
}

/** The scene of a close up, which the pointer's part of the page reads: one item, the phone, its keys where they are
 *  shown. */
export function closeUpScene(facts: CloseUpFacts, layout: CloseUpLayout, scale: number, dpr: number): Scene {
  const { w, h, display } = layout;
  const body = { x: 0, y: 0, w, h };
  return {
    pose: facts.pose,
    scale,
    dpr,
    w,
    h,
    items: [
      {
        device: PHONE,
        view: "close-up",
        side: "front",
        box: body,
        body,
        floor: h,
        screens: [
          {
            display: facts.display.index,
            box: display,
            centre: [display.x + display.w / 2, display.y + display.h / 2],
            exact: null,
            rotate: 0,
          },
        ],
        places: layout.keys.map(({ key, shape }) => ({ key, shape })),
        picture: null,
      },
    ],
    anchor: 0,
  };
}
