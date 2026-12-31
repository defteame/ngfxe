// SPDX-License-Identifier: MPL-2.0
// The phone close up: its display as large as the stage lets it be, and its keys laid out again round it at a finger's
// size, for a phone held sideways, whose whole picture leaves both too small on a phone's screen. Two arrangements are
// laid out here: the keys drawn (`drawn`), and the page upright with the display in its middle (`upright`); the third, the
// whole phone (`whole`), is the stage's own (`./presenter.ts`).
//
// `closeUpFacts` reads what a face says of its keys, by their places, never the phone's name; `closeUpLayout` is a pure
// function of those facts and the stage's size. The result is a scene (`./scene.ts`), so fingers, the mouse, the pen
// and a rocked navigation key find their keys here as on the whole phone, and the boxes of what is not the phone's:
// the page's own controls.

import type { Face } from "../../core/types";
import { displayRoom, within, type DisplaySeen } from "./displayZoom";
import { BOARD, boardKey, keyInfo, keyPlaces, navPart, placeOrder, type KeyPlace } from "./keys";
import { seenDisplay } from "./layout";
import { PHONE, shapeBox, type Box, type Scene, type Shape } from "./scene";

/** How the phone held sideways is shown. */
export type Arrangement = "drawn" | "whole" | "upright";

/** Where a phone without a keyboard has its keys round a wide display sideways: at both sides of it as on its case, or in
 *  one row under it. */
export type KeysAt = "beside" | "below";

type NavAt = Extract<KeyPlace, { on: "nav" }>["at"];
type Cell = Extract<KeyPlace, { on: "keyboard" }>;

/** What a close up is laid out from: a face's keys in the pose, by where they are. Keys are indices in the face. */
export interface CloseUpFacts {
  readonly pose: number;
  readonly display: {
    readonly index: number;
    readonly w: number;
    readonly h: number;
    readonly touch: boolean;
    /** Its columns at the right where the phone writes what the keys beside it do; 0: none. */
    readonly commands: number;
  };
  /** The keys whose words the display itself shows there, from the top. */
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
  /** The latter by where they are on it, the one that switches the phone off among them: at the display's left, those of
   *  the left edge and of the top one; at its right, those of the right edge. */
  readonly rim: { readonly left: readonly number[]; readonly right: readonly number[] };
  /** The one of these that switches the phone off and on: beside the others on a computer alone. */
  readonly power: readonly number[];
}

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
  const worded = display.commands !== undefined;
  const named = (list: readonly string[]) =>
    list.flatMap((name) => keys.filter((k) => k.name === name).map((k) => k.key));
  // the phone's own power key is the page's: one that ends its run is no key to lie beside the others
  const ends = (key: number) => face.functions[key]?.includes("power") === true;
  const arrows = named(BOARD.arrows);
  const rim = (...sides: readonly string[]) =>
    keys.filter(({ place }) => place.on === "edge" && sides.includes(place.side)).map((k) => k.key);
  return {
    pose,
    display: { index, w: display.w, h: display.h, touch: display.touch === true, commands: display.commands ?? 0 },
    words: worded ? beside("right") : [],
    nav: keys.flatMap(({ key, place }) => {
      const part = navPart(place);
      return part === undefined ? [] : [{ key, at: part }];
    }),
    stick: keys.flatMap(({ place }) => (place.on === "keyboard" && place.part !== undefined ? [place] : []))[0] ?? null,
    programs: board.filter((k) => k.cell.row === first).map((k) => k.key),
    leave: named(BOARD.leave),
    hold: named(BOARD.hold),
    go: named(BOARD.go),
    arrows: arrows.length === BOARD.arrows.length ? arrows : [],
    cells: board.filter((k) => k.cell.row !== first),
    left: beside("left"),
    right: worded ? [] : beside("right"),
    edges: keys.filter(({ key, place }) => place.on === "edge" && !ends(key)).map((k) => k.key),
    rim: { left: rim("left", "top"), right: rim("right") },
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

/** What a close up is asked for. */
export interface CloseUpAsk {
  /** The stage, CSS pixels. */
  readonly w: number;
  readonly h: number;
  readonly dpr: number;
  readonly arrangement: Exclude<Arrangement, "whole">;
  /** Where the keys of a phone without a keyboard are; null: where the display is the larger. */
  readonly keysAt: KeysAt | null;
  /** The keyboard's letters in place of the keys for getting about, where the stage has no room for both. */
  readonly letters: boolean;
  /** The programs' keys in place of the digits. */
  readonly programs: boolean;
  /** The display's words on the keys an upright page draws for them, copied as they are now; else their names. */
  readonly copied: boolean;
  /** What stays free at the left and the right end of a phone held sideways, CSS pixels. */
  readonly ends: readonly [number, number];
  /** What the bar's tab takes of a corner of that stage, with a finger's reach of it: nothing else is free for it where
   *  the keys go round it. */
  readonly corner: Box | null;
  /** The same stage as it is with the page's bar hidden, where the bar lies beside it now: the keys are arranged as they
   *  are there, so a bar that comes changes their size and never their places. Null: no bar is beside it. */
  readonly open: Pick<CloseUpAsk, "w" | "ends" | "corner"> | null;
  /** What the page's bar takes of that stage's width as it shows, CSS pixels: a row of keys is one that it leaves a
   *  finger's width to each. */
  readonly bar: number;
  /** What the glass keeps for itself at the stage's foot, CSS pixels: no key lies in it, a display ends over the line that
   *  the glass draws there. */
  readonly foot: number;
  /** How much higher the stage is than with the page's bar at its foot, CSS pixels: an upright page's display stays
   *  where it is as the bar goes and comes. */
  readonly away: number;
  /** A mouse's page: the display as large as it may be, the keys in what is left under it. */
  readonly mouse: boolean;
  /** A computer's full screen: the display as wide or as high as the screen, the keys in what is left under it. */
  readonly bare: boolean;
}

/** One of the phone's keys in a close up: `cap` a drawn key, `word` the part of the display that says what it does,
 *  `copy` a drawn key with a copy of it, `arm` and `centre` a five-way key's. */
export interface CloseUpKey {
  readonly key: number;
  readonly look: "cap" | "word" | "copy" | "arm" | "centre";
  readonly shape: Shape;
  /** Of a word or its copy: the part of the display, its own pixels. */
  readonly part?: Box;
  readonly at?: NavAt;
}

export interface CloseUpLayout {
  readonly arrangement: Exclude<Arrangement, "whole">;
  /** Where its keys are, of a phone that has the choice: `swap` is the key that changes it. Null: it has none. */
  readonly keysAt: KeysAt | null;
  readonly w: number;
  readonly h: number;
  /** The display at Fit, and all the room there is for a larger one between the keys (`./displayZoom.ts`). */
  readonly display: Box;
  readonly room: Box;
  readonly keys: readonly CloseUpKey[];
  /** The five-way keys, each one key from edge to edge. */
  readonly pads: readonly Box[];
  /** The key of the layout itself that changes the letters for the keys for getting about, or the keys beside the display
   *  for a row under it, and back, under the same thumb in both; null: there is nothing to change. */
  readonly swap: Box | null;
  /** The one that puts the programs' keys in the digits' place for the next press, and back; null: they are there. */
  readonly programs: Box | null;
  /** How far from the stage's end the middle of the column of keys is that ends at the tab's corner, CSS pixels: the tab's
   *  sign stands in line with it. Null: no column does. */
  readonly axis: number | null;
}

/** The least width of a window two of whose sides a keyboard's rows go into upright, CSS pixels. */
const NARROW_WINDOW = 500;

/** The arrangement a stage shows close up: the upright page on a narrow one that stands (a computer's small window too,
 *  which is never turned), which has room for nothing else. */
export const arrangementOn = (stage: { readonly w: number; readonly h: number }): Exclude<Arrangement, "whole"> =>
  stage.h > stage.w && stage.w < NARROW_WINDOW ? "upright" : "drawn";

/** The one gap of a close up, CSS pixels: between two keys, across and down, and between the keys and the display. Half of
 *  it is free at the page's edges. */
const G = 4;
const EDGE = G / 2;
/** In a phone's window a display with keys at both sides is as wide as these leave it: half as much is free there between
 *  it and them, and at the page's sides. A finger has all of that with the key beside it (`./touch.ts`). */
const BESIDE = { gap: G / 2, edge: EDGE / 2 } as const;
/** How much of what the glass keeps for itself at the foot is that of its line: an iPhone's is 5 points high, 8 over the
 *  end of the 21. */
const LINE_OF_GLASS = 2 / 3;
/** On a computer's page there is air round the display: between it and its keys, and at the window's edges. */
const AIR = 3 * G;

/** The least height of a row of keys with its gap: a finger's; of a row of letters, as low as a thumb can bear
 *  (5.5 mm); of a computer's, which has a mouse, and of its letters. */
const FINGER = 44 + G;
const LETTERS = 33;
const MOUSE = 38 + G;
const MOUSE_LETTERS = 36;
/** The most: of a finger's keys, of the letters, and of a computer's. */
const FINGER_MOST = 100;
const LETTERS_MOST = 58;
const MOUSE_MOST = 52;
const MOUSE_LETTERS_MOST = 76;
/** The least a column is wide with its gap that has a program's name on its keys, over two rows and over three. */
const NAMED = 56;
const NAMED_LARGE = 64;
/** The most a column of letters is wide. */
const LETTER_MOST = 72;

/** The keys of a phone without a keyboard. In one line under its display: the line's height, and the least and the most
 *  a column of it is wide. */
const LINE = 78;
const LINE_LEAST = 48;
const LINE_MOST = 116;
/** The middle of a five-way key: its side in shares of the key's shorter one, and what it is made, CSS pixels: a finger's
 *  along the longer one, and along the shorter one what the two arms leave of `ARM` each, or `MIDDLE_NARROW`, for a
 *  finger meant for an arm is not to come down on it. In a key too low for that the arms keep `ARM_LEAST`, and it the
 *  least and the most it takes of the key. Its corners, and how far it ends before the line to an arm, which is the
 *  arm's. */
const MIDDLE = 0.36;
const MIDDLE_FULL = 44;
const MIDDLE_NARROW = 34;
const ARM = 28;
const ARM_LEAST = 14;
const LINE_OF_ARM = 0.004;
const MIDDLE_LEAST = 28;
const MIDDLE_MOST = 0.5;
const MIDDLE_ROUND = 8;
/** The least width of a five-way key in a row under the display. */
const PAD_LEAST = 78;
/** At both sides of its display, as on its case. The left column with the five-way key: the least and the most it is
 *  wide; the least and the most of the other. And how much smaller the display may be so than over the keys in a line. */
const PAD_MOST = 148;
const SIDE_LEAST = 44;
const SIDE_MOST = 88;
const SIDED_FOR = 0.98;
/** The least of both in a phone's window. The five-way key's left and right are as sure to a finger there as in one of 78
 *  with a whole gap at both its sides; the other column has a finger's 44 with what is free beside it. */
const BESIDE_LEAST = { left: 80, right: SIDE_LEAST - BESIDE.gap - BESIDE.edge } as const;
/** The five-way key there is as high as two rows of the keys over it, or as what they leave where they are as low as a
 *  finger bears: at the least a narrow middle and what an arm keeps over and under it. */
const PAD_ROWS = 2;
const PAD_LOW = MIDDLE_NARROW + 2 * ARM_LEAST;
/** Two edges that aren't in line are apart by this at the least. */
const APART = 20;

const rect = (x: number, y: number, w: number, h: number): Shape => ({
  rect: { x, y, w: Math.max(0, w), h: Math.max(0, h) },
});

/** Equal columns and rows of keys from edge to edge of a box, the gap between every two: a key takes one or more of them,
 *  or a part of one, and all that begin or end on a line lie in line. The lines are whole device pixels. `pad`: how high
 *  the last two rows are together, where a five-way key in them is lower than two of the others. */
class Grid {
  readonly box: Box;
  readonly cols: number;
  readonly rows: number;
  readonly dpr: number;
  readonly pad: number | null;

  constructor(box: Box, cols: number, rows: number, dpr: number, pad: number | null = null) {
    this.box = box;
    this.cols = cols;
    this.rows = rows;
    this.dpr = dpr;
    this.pad = pad;
  }

  /** The box of `cols` by `rows` of them from a column and a row on. */
  at(col: number, row: number, cols = 1, rows = 1): Box {
    const { x, y, w, h } = this.box;
    const line = (from: number, long: number, n: number, i: number) =>
      Math.round((from + (i * (long + G)) / n) * this.dpr) / this.dpr;
    const [left, right] = [line(x, w, this.cols, col), line(x, w, this.cols, col + cols)];
    const over = this.rows - PAD_ROWS;
    const across = (i: number) => {
      if (this.pad === null) return line(y, h, this.rows, i);
      const first = h - this.pad - G;
      return i <= over ? line(y, first, over, i) : line(y + first + G, this.pad, PAD_ROWS, i - over);
    };
    const [top, foot] = [across(row), across(row + rows)];
    return { x: left, y: top, w: right - left - G, h: foot - top - G };
  }
}

/** The height of `n` rows of keys, each `pitch` with its gap. */
const rowsHigh = (n: number, pitch: number) => n * pitch - G;

/** `total` columns among keys, a whole number to each: those with the longest names have one more. */
function shares(total: number, lengths: readonly number[]): number[] {
  const each = Math.floor(total / lengths.length);
  const longest = lengths.map((n, i) => [n, i] as const).sort((a, b) => b[0] - a[0] || a[1] - b[1]);
  const more = new Set(longest.slice(0, total - each * lengths.length).map(([, i]) => i));
  return lengths.map((_, i) => each + (more.has(i) ? 1 : 0));
}

/** A close up being laid out. */
class Sheet {
  readonly keys: CloseUpKey[] = [];
  readonly pads: Box[] = [];
  swap: Box | null = null;
  programs: Box | null = null;
  axis: number | null = null;

  readonly facts: CloseUpFacts;

  constructor(facts: CloseUpFacts) {
    this.facts = facts;
  }

  cap(key: number | undefined, { x, y, w, h }: Box): void {
    if (key !== undefined) this.keys.push({ key, look: "cap", shape: rect(x, y, w, h) });
  }

  /** Keys side by side in a row, each `cols` columns wide. */
  row(keys: readonly (number | undefined)[], grid: Grid, col: number, row: number, cols = 1): void {
    keys.forEach((key, i) => {
      this.cap(key, grid.at(col + i * cols, row, cols));
    });
  }

  /** The programs' keys in a row over `cols` columns, one with a longer name wider. */
  named(names: readonly string[], grid: Grid, col: number, row: number, cols: number, step: number): void {
    const { programs } = this.facts;
    const wide = shares(
      cols / step,
      programs.map((k) => keyInfo(names[k] ?? "")?.label.length ?? 0),
    );
    let at = col;
    programs.forEach((key, i) => {
      const own = (wide[i] ?? 0) * step;
      this.cap(key, grid.at(at, row, own));
      at += own;
    });
  }

  /** The five-way key as one key: its middle larger along its longer side, all round it the arms, parted on the key's
   *  diagonals. A finger has them up to the display's edge and the page's (`./touch.ts`). */
  pad({ x, y, w, h }: Box): void {
    if (this.facts.nav.length === 0) return;
    this.pads.push({ x, y, w, h });
    const [cx, cy, short] = [x + w / 2, y + h / 2, Math.min(w, h)];
    const c = Math.max(Math.min(MIDDLE_LEAST, short * MIDDLE_MOST), short * MIDDLE);
    const made = (side: number, along: boolean) => {
      const most = Math.min(MIDDLE_FULL, side - 2 * ARM_LEAST);
      return Math.max(c, along ? most : Math.min(most, Math.max(MIDDLE_NARROW, side - 2 * ARM)));
    };
    const corners = { nw: [x, y], ne: [x + w, y], se: [x + w, y + h], sw: [x, y + h] } satisfies Record<
      string,
      [number, number]
    >;
    const ends = { up: ["nw", "ne"], right: ["ne", "se"], down: ["se", "sw"], left: ["sw", "nw"] } as const;
    // the middle first: the arms' areas end at it
    const order = [...this.facts.nav].sort((a, b) => Number(b.at === "centre") - Number(a.at === "centre"));
    for (const { key, at } of order) {
      if (at === "centre") {
        const r = Math.min(MIDDLE_ROUND, c / 3);
        const [cw, ch] = [made(w, w > h) - 2 * LINE_OF_ARM, made(h, h >= w) - 2 * LINE_OF_ARM];
        const rect = { x: cx - cw / 2, y: cy - ch / 2, w: cw, h: ch };
        this.keys.push({ key, look: "centre", shape: { rect, r: [r, r, r, r] }, at });
      } else {
        const [from, to] = ends[at];
        this.keys.push({ key, look: "arm", shape: { polygon: [corners[from], corners[to], [cx, cy]] }, at });
      }
    }
  }

  /** The five-way key in a row too low for two arms over each other: one key as well, its parts side by side. */
  flat({ x, y, w, h }: Box): void {
    this.pads.push({ x, y, w, h });
    const order = ["left", "up", "centre", "down", "right"] as const;
    order.forEach((at, i) => {
      const key = this.facts.nav.find((k) => k.at === at)?.key;
      if (key === undefined) return;
      const [from, to] = [x + (i * w) / order.length, x + ((i + 1) * w) / order.length];
      const corners: [number, number][] = [[from, y], [to, y], [to, y + h], [from, y + h]]; // prettier-ignore
      const shape: Shape =
        at === "centre" ? { rect: { x: from, y, w: to - from, h }, r: [0, 0, 0, 0] } : { polygon: corners };
      this.keys.push({ key, look: at === "centre" ? "centre" : "arm", shape, at });
    });
  }

  /** All the keys of a phone without a keyboard in one line, in the order they have on its case: the five-way key and
   *  those left of the display, those of the case's edges, those right of the display. `most`: the most a key is wide. */
  lined({ x, y, w, h }: Box, dpr: number, most = Infinity): void {
    const { nav, left, right, rim } = this.facts;
    const keys = [...left, ...rim.left, ...rim.right, ...right];
    const n = keys.length;
    // the five-way key as two of the others, or what they leave of the line where they would be too narrow for a finger,
    // its middle a finger's width; one that is wider than high is as they are
    const least = Math.max(MIDDLE_FULL + 2 * ARM_LEAST + G, w + G - n * LINE_LEAST);
    const pad = nav.length === 0 ? 0 : (w + G) / (n + 1) > h ? 1 : Math.min(2, (n * least) / (w + G - least));
    const cols = n + pad;
    const wide = Math.min(w, cols * most - G);
    const grid = new Grid({ x: x + (w - wide) / 2, y, w: wide, h }, cols, 1, dpr);
    if (pad > 0) this.pad(grid.at(0, 0, pad));
    this.row(keys, grid, pad, 0);
  }

  /** The keyboard's rows as the phone has them, in the columns and rows of a grid from a column and a row on; `names`: the
   *  programs' keys in the first of these between its two ends. */
  board(grid: Grid, col: number, row: number, names: readonly string[] | null = null): void {
    const { stick } = this.facts;
    const top = Math.min(...this.facts.cells.map((c) => c.cell.row));
    const line = this.facts.cells.filter((c) => c.cell.row === top);
    const between = names === null ? [] : line.slice(1, -1);
    const [one, last] = [between[0]?.cell, between[between.length - 1]?.cell];
    if (names !== null && one !== undefined && last !== undefined)
      this.named(names, grid, col + one.start, row, last.start + last.width - one.start, LETTER / 2);
    for (const { key, cell } of this.facts.cells)
      if (!between.some((c) => c.key === key))
        this.cap(key, grid.at(col + cell.start, row + cell.row - top, cell.width, cell.rows));
    if (stick !== null) this.pad(grid.at(col + stick.start, row + stick.row - top, stick.width, stick.rows));
  }

  /** The words' places on the display `d` where they are the keys. */
  words(d: Box): CloseUpKey[] {
    return wordKeys(this.facts, new Set(this.keys.map((o) => o.key))).map((key, i) => {
      const part = wordPart(this.facts, i);
      return { key, look: "word", shape: { rect: partBox(this.facts, part, d) }, part };
    });
  }
}

/** The keyboard's letters on an upright page: rows of ten, as on a phone of today, each key a share of them wide.
 *  Those of its signs that fit are in the row over the digits. All of them begin and end on the lines of halves of a
 *  letter's key. */
const NARROW: readonly (readonly (readonly [string, number])[])[] = [
  [
    ["tab", 2],
    ["caps", 2],
    ["equals", 1.5],
    ["hash", 1.5],
    ["semicolon", 1.5],
    ["slash", 1.5],
  ],
  Array.from("1234567890", (c) => [c, 1] as const),
  Array.from("qwertyuiop", (c) => [c, 1] as const),
  Array.from("asdfghjkl'", (c) => [c === "'" ? "quote" : c, 1] as const),
  [["lshift", 1.5], ...Array.from("zxcvbnm", (c) => [c, 1] as const), ["backspace", 1.5]],
  [
    ["func", 1.5],
    ["comma", 1],
    ["space", 2.5],
    ["fullstop", 1],
    ["enter", 2],
  ],
];
/** Before the last of these rows: the key that takes the letters away again. */
const NARROW_SWAP = 2;

/** Where the display says what the `i`th of the keys beside it does, its own pixels: an equal part of the height of the
 *  columns it keeps for these words. */
export function wordPart({ display, words }: Pick<CloseUpFacts, "display" | "words">, i: number): Box {
  const h = display.h / words.length;
  return { x: display.w - display.commands, y: i * h, w: display.commands, h };
}

/** Where a part of the display (its own pixels) is with the display at `d`. */
export function partBox({ display }: Pick<CloseUpFacts, "display">, part: Box, d: Box): Box {
  const k = d.w / display.w;
  return { x: d.x + part.x * k, y: d.y + part.y * k, w: part.w * k, h: part.h * k };
}

/** The keys whose word on the display is pressed for them: all of those beside it in a layout that has none of them, so a
 *  person has one place for each. `there`: the layout's other keys, a close up's or the whole phone's. */
export function wordKeys({ words }: Pick<CloseUpFacts, "words">, there: ReadonlySet<number>): readonly number[] {
  return words.some((key) => there.has(key)) ? [] : words;
}

/** The close up of a phone with these facts on a stage. */
export function closeUpLayout(face: Pick<Face, "names">, facts: CloseUpFacts, ask: CloseUpAsk): CloseUpLayout {
  const sheet = new Sheet(facts);
  const done = (display: Box): CloseUpLayout => ({
    arrangement: ask.arrangement,
    keysAt: null,
    w: ask.w,
    h: ask.h,
    display,
    room: display,
    keys: [...sheet.words(display), ...sheet.keys],
    pads: sheet.pads,
    swap: sheet.swap,
    programs: sheet.programs,
    axis: sheet.axis,
  });
  const board = facts.cells.length > 0;
  const laid = (): CloseUpLayout => {
    if (ask.arrangement === "upright") return (board ? uprightBoard : uprightPad)(face, sheet, ask, done);
    if (ask.mouse) return large(face, sheet, ask, done);
    if (!board) return widePad(face, sheet, ask, done);
    const between = ({ w, ends: [left, right] }: Pick<CloseUpAsk, "w" | "ends">) => w - left - right;
    const h = ask.h - ask.foot;
    const plan = boardPlan(facts, { w: between(ask.open ?? ask), h, dpr: ask.dpr });
    return moved(wideBoard(face, sheet, { ...ask, w: between(ask), h }, plan, done), ask.ends[0]);
  };
  const layout = laid();
  const { keys, pads, swap, programs } = layout;
  const taken = [
    ...keys.flatMap((k) => (k.look === "word" ? [] : [shapeBox(k.shape)])),
    ...pads,
    ...[swap, programs].filter((b) => b !== null),
  ];
  return { ...layout, room: displayRoom(layout.display, taken, { ...ask, gap: ask.mouse ? AIR : G }) };
}

/** A shape `by` further right. */
function shifted(shape: Shape, by: number): Shape {
  if ("rect" in shape) return { ...shape, rect: { ...shape.rect, x: shape.rect.x + by } };
  if ("ellipse" in shape) return { ellipse: { ...shape.ellipse, x: shape.ellipse.x + by } };
  return { polygon: shape.polygon.map(([x, y]) => [x + by, y]) };
}

/** The layout `by` further right. */
function moved(layout: CloseUpLayout, by: number): CloseUpLayout {
  const box = (b: Box): Box => ({ ...b, x: b.x + by });
  return {
    ...layout,
    display: box(layout.display),
    keys: layout.keys.map((k) => ({ ...k, shape: shifted(k.shape, by) })),
    pads: layout.pads.map(box),
    swap: layout.swap === null ? null : box(layout.swap),
    programs: layout.programs === null ? null : box(layout.programs),
  };
}

type Names = Pick<Face, "names">;

/** The width of a letter's key as a keyboard's places have it. */
const LETTER = 8;

/** How wide a keyboard is, in those. */
const boardWide = ({ cells }: CloseUpFacts): number => Math.max(...cells.map((c) => c.cell.start + c.cell.width));

/** How many rows the keyboard has under the programs' keys. */
const boardRows = ({ cells }: CloseUpFacts): number =>
  Math.max(...cells.map((c) => c.cell.row + c.cell.rows)) - Math.min(...cells.map((c) => c.cell.row));

type Done = (display: Box) => CloseUpLayout;

/** A length on whole device pixels. */
const whole = (n: number, dpr: number) => Math.floor(n * dpr) / dpr;

/** The keys for getting about under a display held sideways: how many columns and rows of them there are. Over two rows
 *  the programs' names have less room, the display more. */
const ABOUT = { low: [12, 2], high: [8, 3] } as const;

/** They themselves: the programs' keys over those out of a menu and into it, those held with another, the arrow keys and
 *  those that go on, the five-way key at the right end as high as two rows. The key for the letters is at the lower left,
 *  where a thumb has the one that takes them away. */
function about(sheet: Sheet, grid: Grid): void {
  const { programs, leave, hold, arrows, go } = sheet.facts;
  const [esc, menu] = leave;
  const [left, up, down, right] = arrows;
  if (grid.rows === 2) {
    sheet.row([esc, ...programs], grid, 0, 0);
    sheet.swap = grid.at(0, 1);
    sheet.row([menu, ...hold, ...arrows, go[0]], grid, 1, 1);
    sheet.cap(go[1], grid.at(9, 0, 1, 2));
    sheet.pad(grid.at(10, 0, 2, 2));
    return;
  }
  sheet.row(programs, grid, 0, 0);
  // the arrow keys as on every keyboard, up over down; Shift and Tab beside the one that goes up, so there is no hole
  sheet.row([esc, menu, hold[1], up, go[0]], grid, 0, 1);
  sheet.swap = grid.at(0, 2);
  sheet.row([hold[0], left, down, right], grid, 1, 2);
  sheet.cap(go[1], grid.at(5, 1, 1, 2));
  sheet.pad(grid.at(6, 1, 2, 2));
}

/** How wide a phone's display is on a stage sideways over keys `low` high. */
const wideOver = ({ display }: CloseUpFacts, { w, h, dpr }: Pick<CloseUpAsk, "w" | "h" | "dpr">, low: number): number =>
  whole(Math.min(w, ((h - 2 * EDGE - low - G) * display.w) / display.h), dpr);

/** How a phone with a keyboard is arranged sideways. */
interface BoardPlan {
  /** Every row of the keyboard is there with the programs' keys, none less than a finger's; else its letters and the keys
   *  for getting about change places. */
  readonly all: boolean;
  /** The keys for getting about over two rows, and as wide as the stage whatever the display is. */
  readonly two: boolean;
  readonly across: boolean;
  /** How wide the first column is beside the letters, the layout's own keys', as a keyboard's places have it. */
  readonly own: number;
}

/** The arrangement a stage has room for. */
function boardPlan(facts: CloseUpFacts, stage: Pick<CloseUpAsk, "w" | "h" | "dpr">): BoardPlan {
  const { w: W } = stage;
  const over = (low: number) => wideOver(facts, stage, low);
  const all = over(rowsHigh(3, FINGER));
  const under = stage.h - 2 * EDGE - (all * facts.display.h) / facts.display.w;
  const wide = boardWide(facts);
  // half as wide again as a letter's on a stage where their words need that
  const own = ((W + G) * LETTER) / (wide + LETTER) < FINGER ? 1.5 * LETTER : LETTER;
  // two rows where the display gains by it, or where the names have as much room as over three
  const large = over(rowsHigh(2, FINGER));
  const two = ((large > all ? W : large) + G) / ABOUT.low[0] >= (large > all ? NAMED : NAMED_LARGE);
  const [cols] = two ? ABOUT.low : ABOUT.high;
  // as wide as the display; as the stage where the key for the letters would lie beside the one that takes them away
  const kw = aboutWide(two ? large : all, cols);
  const across = (W - kw) / 2 + (kw + G) / cols / 2 > ((W + G) * own) / (wide + own) - G;
  return { all: under >= (boardRows(facts) + 1) * FINGER, two, across, own };
}

/** How wide the keys for getting about are under a display. */
const aboutWide = (display: number, cols: number) => Math.max(display, cols * NAMED - G);

/** A phone with a keyboard, sideways: the display with its words over the keys, arranged so. */
function wideBoard({ names }: Names, sheet: Sheet, ask: CloseUpAsk, plan: BoardPlan, done: Done): CloseUpLayout {
  const { w: W, dpr } = ask;
  const H = ask.h - 2 * EDGE;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const n = boardRows(facts);
  const over = (low: number) => wideOver(facts, ask, low);
  const centred = (dw: number, foot: number): Box => {
    const at = (v: number) => Math.round(v * dpr) / dpr;
    // a stage with room to spare keeps display and keys together, in its middle
    const spare = Math.max(0, H - dw / wide - G - foot);
    return { x: at((W - dw) / 2), y: at(EDGE + spare / 2), w: dw, h: dw / wide };
  };
  /** The grid of the keys under a display, as wide as they are asked for and as high as there is room up to `most`. */
  const under = (dw: number, kw: number, cols: number, rows: number, most: number): readonly [Box, Grid] => {
    const pitch = Math.min(most, (H - dw / wide) / rows);
    const d = centred(dw, rowsHigh(rows, pitch));
    const w = whole(Math.min(W, kw), dpr);
    const box = { x: whole((W - w) / 2, dpr), y: d.y + d.h + G, w, h: rowsHigh(rows, pitch) };
    return [d, new Grid(box, cols, rows, dpr)];
  };
  const across = boardWide(facts);
  const all = over(rowsHigh(3, FINGER));
  if (plan.all) {
    // no wider than the keys are high: a letter's key on a large stage
    const pitch = Math.min(LETTERS_MOST, (H - all / wide) / (n + 1));
    const [d, grid] = under(all, pitch * 1.35 * (across / LETTER), across, n + 1, LETTERS_MOST);
    const { programs } = facts;
    sheet.row(programs, grid, 0, 0, across / programs.length);
    sheet.board(grid, 0, 1);
    return done(d);
  }
  if (ask.letters) {
    const { own } = plan;
    const dw = over(rowsHigh(n, LETTERS));
    const [d, grid] = under(dw, ((across + own) / LETTER) * LETTER_MOST, across + own, n, LETTERS_MOST);
    const high = Math.ceil(n / 2);
    sheet.programs = grid.at(0, 0, own, high);
    sheet.swap = grid.at(0, high, own, n - high);
    sheet.board(grid, own, 0, ask.programs ? names : null);
    return done(d);
  }
  const [cols, rows] = plan.two ? ABOUT.low : ABOUT.high;
  const dw = plan.two ? over(rowsHigh(2, FINGER)) : all;
  const [d, grid] = under(dw, plan.across ? W : aboutWide(dw, cols), cols, rows, FINGER_MOST);
  about(sheet, grid);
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

/** The width under which the programs' keys have a row of their own under a computer's display. */
const TWO_ROWS = 1180;

/** A computer's window: the display as large as it may be, and under it, as wide as it is with the buttons beside its
 *  words, the phone's keyboard; where the room it leaves is less, the programs' keys and those for getting about, in two
 *  rows or one. The display gives way to these alone. */
function large(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr } = ask;
  const { facts } = sheet;
  const pad = ask.bare ? 0 : AIR;
  const fits: Fits = (most) => sized(facts.display, most, dpr, ask.bare);
  const rows = facts.cells.length === 0 ? 0 : boardRows(facts);
  const narrow = rows > 0 && W < TWO_ROWS;
  // over the display, between it and its keys, and under them: a full screen's display begins at the glass
  const gaps = pad + 2 * AIR;
  const s = fits({ w: W - 2 * pad, h: H - gaps - (rows === 0 ? LINE : rowsHigh(narrow ? 2 : 1, MOUSE)) });
  const under = H - s.h - gaps + G;
  const all = rows > 0 && under / (rows + 1) >= MOUSE_LETTERS;
  const two = rows > 0 && !all && (narrow || under >= 2 * MOUSE);
  const n = all ? rows + 1 : two ? 2 : 1;
  const foot = rows === 0 ? LINE : rowsHigh(n, Math.min(all ? MOUSE_LETTERS_MOST : MOUSE_MOST, under / n));
  const spare = H - s.h - foot - AIR - (ask.bare ? AIR : 0);
  const at = (v: number) => Math.round(v * dpr) / dpr;
  const d = { x: at((W - s.w) / 2), y: at(Math.max(pad, spare / 2)), ...s };
  const inset = Math.max(pad, EDGE);
  if (rows === 0) {
    const least = { left: PAD_LEAST, right: SIDE_LEAST };
    const stage = { w: W - 2 * pad, h: H - 2 * inset, top: inset, end: H - inset, gap: AIR, edge: inset, least };
    const sides = sided(facts, stage, null, fits);
    const y = at(d.y + s.h + AIR);
    if (sides === null) {
      const w = Math.min(W - 2 * AIR, Math.max(s.w, 10 * NAMED));
      sheet.lined({ x: at((W - w) / 2), y, w: at(w), h: foot }, dpr, LINE_MOST);
      return { ...done(d), keysAt: "below" };
    }
    const beside = ask.keysAt === null ? sides.d.w >= s.w : ask.keysAt === "beside";
    if (beside) {
      const span = { top: d.y, foot: y + foot };
      return { ...done(besides(face, sheet, sides, { ...ask, foot: 0 }, inset, span)), keysAt: "beside" };
    }
    // from column to column, or from the display's edge where that is nearly in line
    const { left, right, rw } = columnsOf(sides, ask);
    const [from, to] = [inLine(left, d.x), inLine(right + rw, d.x + d.w)];
    sheet.swap = { x: to - rw, y, w: rw, h: foot };
    sheet.lined({ x: from, y, w: to - rw - G - from, h: foot }, dpr);
    return { ...done(d), keysAt: "below" };
  }
  const w = Math.min(W - 2 * AIR, Math.max(s.w, 8 * NAMED));
  const box = { x: at((W - w) / 2), y: at(d.y + s.h + AIR), w: at(w), h: foot };
  const { programs, leave, arrows } = facts;
  if (all) {
    const grid = new Grid(box, boardWide(facts), n, dpr);
    sheet.row(programs, grid, 0, 0, boardWide(facts) / programs.length);
    sheet.board(grid, 0, 1);
    return done(d);
  }
  const cells = (...names: readonly string[]) =>
    names.flatMap((name) => facts.cells.filter((c) => c.name === name).map((c) => c.key));
  const middle = facts.nav.filter((k) => k.at === "centre").map((k) => k.key);
  const others = [...leave, ...cells(BOARD.chr, BOARD.ctrl), ...arrows, ...middle, ...cells(...BOARD.line)];
  if (two) {
    const each = others.length * programs.length;
    const grid = new Grid(box, each, 2, dpr);
    sheet.row(programs, grid, 0, 0, others.length);
    sheet.row(others, grid, 0, 1, programs.length);
  } else {
    // a program's name has half as much room again as a sign
    const grid = new Grid(box, 3 * programs.length + 2 * others.length, 1, dpr);
    sheet.row(programs, grid, 0, 0, 3);
    sheet.row(others, grid, 3 * programs.length, 0, 2);
  }
  return done(d);
}

/** An upright page's keys: the most a row is high with its gap, and all of them. */
const UP_ROW = 72;
const UP_HIGH = 336;
/** The rows of a phone with a keyboard there: with its keys for getting about, and what those of its letters have over
 *  them. */
const UP_ROWS = 6;
const UP_OVER = 3;

/** The keys at an upright page's foot, for a thumb: `rows` of them in `cols` columns, under what ends at `from`. */
function atFoot({ w, h, dpr }: CloseUpAsk, cols: number, rows: number, from: number, most: number): Grid {
  const pitch = Math.min(most, (h - EDGE - from) / rows);
  const high = whole(rowsHigh(rows, pitch), dpr);
  return new Grid({ x: EDGE, y: h - EDGE - high, w: whole(w - 2 * EDGE, dpr), h: high }, cols, rows, dpr);
}

/** The display across an upright page, in the middle between its top and its keys; `least` stays free under it. */
function amid(facts: CloseUpFacts, keys: Grid, { w: W, h, away, dpr }: CloseUpAsk, least = 0): Box {
  const w = whole(W - 2 * EDGE, dpr);
  const high = (w * facts.display.h) / facts.display.w;
  const top = keys.box.y;
  const y = Math.min((top - away - high) / 2, top - G - high, h - away - EDGE - least - high);
  return { x: EDGE, y: Math.max(EDGE, whole(y, dpr)), w, h: high };
}

/** A phone with a keyboard on an upright page: its keys at the page's foot for a thumb, the display in the middle of
 *  what the keys for getting about leave. The letters, which are higher, get along with what is under it: it stays where
 *  it is as they come and go. The keys beside the display's words are over all the others. */
function uprightBoard(_: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { facts } = sheet;
  const { words, programs, leave, hold, arrows, go } = facts;
  const [esc, menu] = leave;
  const [left, up, down, right] = arrows;
  const from = EDGE + ((ask.w - 2 * EDGE) * facts.display.h) / facts.display.w;
  const low = atFoot(ask, 8, UP_ROWS, from, UP_HIGH / UP_ROWS);
  const n = UP_OVER + NARROW.length;
  const d = amid(facts, low, ask, n * FINGER);
  const commands = (grid: Grid) => {
    const each = grid.cols / words.length;
    words.forEach((key, i) => {
      const box = grid.at(i * each, 0, each);
      if (!ask.copied) sheet.cap(key, box);
      else sheet.keys.push({ key, look: "copy", shape: { rect: box }, part: wordPart(facts, i) });
    });
  };
  const named = (grid: Grid, row: number) => {
    const each = grid.cols / 4;
    programs.forEach((key, i) => {
      sheet.cap(key, grid.at((i % 4) * each, row + Math.floor(i / 4), each));
    });
  };
  if (!ask.letters) {
    commands(low);
    named(low, 1);
    // the key for the letters at the lower left, where they have the one that takes them away; the arrow keys as on every
    // keyboard, up over down
    sheet.row(leave, low, 0, 3, 2);
    sheet.row([...hold, go[0], up], low, 0, 4);
    sheet.swap = low.at(0, 5, 2);
    sheet.row([left, down, right], low, 2, 5);
    sheet.cap(go[1], low.at(4, 3, 1, 2));
    sheet.pad(low.at(5, 3, 3, 3));
    return done(d);
  }
  // in halves of a letter's key
  const grid = atFoot(ask, 20, n, d.y + d.h, LETTERS_MOST);
  commands(grid);
  sheet.cap(facts.cells.find((c) => c.name === BOARD.ctrl)?.key, grid.at(0, 1, 4));
  sheet.programs = grid.at(0, 2, 4);
  sheet.swap = grid.at(0, n - 1, 2 * NARROW_SWAP);
  sheet.row([esc, up, menu], grid, 4, 1, 3);
  sheet.row([left, down, right], grid, 4, 2, 3);
  sheet.pad(grid.at(13, 1, 7, 2));
  // the programs' keys are in the place of the two rows over the letters
  const rows = ask.programs ? 2 : 0;
  if (rows > 0) named(grid, UP_OVER);
  NARROW.slice(rows).forEach((row, j, { length }) => {
    let at = j === length - 1 ? 2 * NARROW_SWAP : 0;
    for (const [name, wide] of row) {
      const key = facts.cells.find((c) => c.name === boardKey(name))?.key;
      sheet.cap(key, grid.at(at, UP_OVER + rows + j, 2 * wide));
      at += 2 * wide;
    }
  });
  return done(d);
}

/** The size of a display that has `most` of the room. */
type Fits = (most: { w: number; h: number }) => { w: number; h: number };

/** A display between its phone's keys: its size, how wide the columns at its sides are and what is between them and it,
 *  in how many rows the keys of both are with the five-way key's two, how many of the keys of the case's left and upper
 *  edges are side by side at the head of the left one, how high the five-way key is, and what stays free at the left.
 *  `round`: the corner at the left that the column there goes round; `lost`: the end of the right one whose row is a
 *  corner's, and how far that one goes from there. */
interface Sided {
  readonly d: { readonly w: number; readonly h: number };
  readonly left: number;
  readonly right: number;
  readonly gap: number;
  readonly edge: number;
  readonly rows: number;
  readonly head: number;
  readonly pad: number;
  readonly aside: number;
  readonly round: Box | null;
  readonly lost: { readonly at: "head" | "foot"; readonly to: number } | null;
}

/** A stage with a phone's keys at the sides of its display: how wide it is, how high the display may be there, and from
 *  where to where its keys may be; what is free between them and it, and the least that their columns are wide. */
interface SidedStage {
  readonly w: number;
  readonly h: number;
  readonly top: number;
  readonly end: number;
  readonly gap: number;
  readonly edge: number;
  readonly least: { readonly left: number; readonly right: number };
}

/** Whether a corner's box is at the stage's right. */
const atRight = ({ x, w }: Box, W: number): boolean => x + w / 2 > W / 2;

/** What a corner takes of the columns from `top` to `end`, at their head or at their foot: at the left all that it has,
 *  at the right what it has beyond the least row. */
function cutOf({ round, lost }: Pick<Sided, "round" | "lost">, top: number, end: number) {
  const [from, to] =
    lost !== null
      ? lost.at === "head"
        ? [lost.to - FINGER, end]
        : [top, lost.to + FINGER]
      : round === null
        ? [top, end]
        : round.y < (top + end) / 2
          ? [round.y + round.h, end]
          : [top, round.y];
  return { head: Math.max(0, from - top), foot: Math.max(0, end - to) };
}

/** The rows of a left column `high` high with `n` rows of keys over the five-way key, beside a right one of `others`: all
 *  of one height, the five-way key as two of them, or the keys as low as a finger bears and it as high as they leave it.
 *  `rows`: with its two; `high`: what they take of the height. Null: too little is left for it. */
function columnOf(n: number, others: number, high: number): (Pick<Sided, "rows" | "pad"> & { high: number }) | null {
  const even = Math.max(n + PAD_ROWS, others);
  const pitch = Math.min(FINGER_MOST, (high + G) / even);
  if (pitch >= FINGER) return { rows: even, pad: rowsHigh(PAD_ROWS, pitch), high: rowsHigh(even, pitch) };
  // the right one's last key is beside all of it then
  const over = Math.max(n, others - 1);
  const pad = high - over * FINGER;
  return pad < PAD_LOW ? null : { rows: over + PAD_ROWS, pad, high };
}

/** How many rows the edges' keys have at the head of the left column, and that column has over its five-way key; how many
 *  the right one has keys, with the row that isn't theirs. */
function sidesOf({ left, right, rim }: CloseUpFacts, { head, lost }: Pick<Sided, "head" | "lost">) {
  const first = Math.ceil(rim.left.length / head);
  // with the key that puts them under the display
  return { first, over: first + left.length, others: (lost === null ? 1 : 2) + rim.right.length + right.length };
}

/** The keys of a phone without a keyboard at both sides of its display, as they are on its case: at the left those of
 *  its left and upper edge, those left of the display and at the foot, for a thumb, the five-way key; at the right those
 *  of its right edge and those right of the display. Each stays at its side and in this order whatever the stage: on a
 *  low one the five-way key is lower, or the edges' keys are side by side. A corner that is not theirs has the first row
 *  of the right side; at the left the column ends at it, or stands beside it where the display loses little by that. The
 *  display is as large as they leave it; null: they have no room so. `as`: the same with the page's bar hidden, whose
 *  rows this one has too. */
function sided(
  facts: CloseUpFacts,
  stage: SidedStage,
  corner: Box | null,
  fits: Fits,
  as: Sided | null = null,
): Sided | null {
  const { left, right, rim, nav } = facts;
  if (nav.length === 0 || left.length === 0 || right.length === 0) return null;
  const n = Math.max(1, rim.left.length);
  // no row of them ends in a hole
  const heads = Array.from({ length: n }, (_, i) => i + 1).filter((h) => n % h === 0 && (as === null || h === as.head));
  const { gap, edge, least } = stage;
  const W = stage.w;
  const across = corner !== null && atRight(corner, W);
  const asides = corner === null || across ? [0] : [0, corner.x + corner.w];
  const own: Sided["lost"] = !across
    ? null
    : corner.y < stage.h / 2
      ? { at: "head", to: corner.y + corner.h }
      : { at: "foot", to: corner.y };
  const lost = as === null ? own : as.lost;
  const plans = heads.flatMap((head) =>
    asides.flatMap((aside): Sided[] => {
      const round = aside > 0 || across ? null : corner;
      const cl = Math.max(least.left, head * FINGER - G);
      const room = { w: W - aside - cl - least.right - 2 * gap, h: stage.h };
      const { over, others } = sidesOf(facts, { head, lost });
      const cut = cutOf({ round, lost }, stage.top, stage.end);
      const column = columnOf(over, others, stage.end - stage.top - cut.head - cut.foot);
      if (column === null || room.w <= 0) return [];
      const d = fits(room);
      // what the display leaves of the width goes to the keys of both
      const spare = Math.max(0, room.w - d.w);
      const more = Math.min(SIDE_MOST - least.right, spare * 0.4);
      const wide = Math.min(Math.max(cl, PAD_MOST), cl + spare - more);
      const { rows, pad } = column;
      return [{ d, left: wide, right: least.right + more, gap, edge, rows, head, pad, aside, round, lost }];
    }),
  );
  // of two with as large a display the one closer to the case, which comes first; a little of it for a higher five-way key
  const [best] = plans.sort((a, b) => b.d.w - a.d.w || a.head - b.head);
  if (best === undefined) return null;
  const like = plans.filter((p) => p.head === best.head && p.d.w >= SIDED_FOR * best.d.w);
  return like.sort((a, b) => b.pad - a.pad)[0] ?? best;
}

/** The height a display has from the stage's top there: in the middle of what the glass leaves, down to `end`; one that is
 *  higher begins at its top. */
const middleOf = (high: number, inset: number, end: number) => Math.max(inset, (inset + end - high) / 2);

/** Where the two columns of such an arrangement are across a stage, and the display between them. */
function columnsOf(plan: Sided, { w, dpr }: Pick<CloseUpAsk, "w" | "dpr">) {
  const { gap, aside, d } = plan;
  const at = (n: number) => Math.round(n * dpr) / dpr;
  const [lw, rw] = [at(plan.left), at(plan.right)];
  const x = Math.max(aside > 0 ? aside + plan.edge : 0, (w - lw - d.w - rw - 2 * gap) / 2);
  const display = at(x + lw + gap);
  return { left: at(display - gap - lw), lw, display, right: at(display + d.w + gap), rw };
}

/** From where to where a stage's height is taken by a display with its keys under it. The keys at its sides are as high,
 *  so the layout's own key is at the same place in both, under the finger that has just pressed it. */
interface Span {
  readonly top: number;
  readonly foot: number;
}

/** An edge of the keys at the display's where it is nearly in line with it: closer than NEAR it looks like a mistake. */
const NEAR = 3 * G;
const inLine = (edge: number, other: number): number => (Math.abs(edge - other) < NEAR ? other : edge);

/** The rows of both columns of such an arrangement: from where on, how high, and what of the stage the right one has
 *  beyond the left one's ends, `up` and `down`, where a corner is. */
function rowsOf(
  facts: CloseUpFacts,
  plan: Sided,
  { h, foot, dpr }: Pick<CloseUpAsk, "h" | "foot" | "dpr">,
  inset: number,
  span: Span,
) {
  const at = (n: number) => Math.round(n * dpr) / dpr;
  const end = h - Math.max(inset, foot);
  const { over, others } = sidesOf(facts, plan);
  const within = (top: number, foot: number) => {
    const cut = cutOf(plan, top, foot);
    const column = columnOf(over, others, foot - top - cut.head - cut.foot);
    return column === null ? null : { top: top + cut.head, foot: foot - cut.foot, cut, ...column };
  };
  // as high as the display with the keys under it, or as the display itself, where that is enough for the keys, else as
  // high as the glass leaves
  const top = at(middleOf(plan.d.h, inset, end));
  const beside = within(inLine(span.top, top), Math.min(inLine(span.foot, top + plan.d.h), end));
  const own = beside !== null && beside.pad >= rowsHigh(PAD_ROWS, FINGER) ? beside : within(inset, end);
  if (own === null) return null;
  const { rows, pad, high, cut } = own;
  const spare = own.foot - own.top - high;
  const past = (n: number) => (spare < 1 && n >= APART ? at(n) : 0);
  // keys as high as they may be end at the foot, for a thumb
  return { y: at(own.top + spare), high: at(high), rows, pad, up: past(cut.head), down: past(cut.foot) };
}

/** That arrangement in the middle of a stage; the display's box. `inset`: what stays free at the stage's edges. `as`: the
 *  same with the page's bar hidden, where the bar is shown: each key stays at its height, and what the tab's corner took
 *  is the key's next to it. */
function besides(
  { names }: Names,
  sheet: Sheet,
  plan: Sided,
  ask: Pick<CloseUpAsk, "w" | "h" | "dpr" | "foot">,
  inset: number,
  span: Span,
  as: Sided | null = null,
): Box {
  const { left, right, rim } = sheet.facts;
  const { head, lost } = plan;
  const { w: W, h: H, dpr } = ask;
  const at = (n: number) => Math.round(n * dpr) / dpr;
  const { left: lx, lw, display, right: rx, rw } = columnsOf(plan, ask);
  const d = { x: display, y: at(middleOf(plan.d.h, inset, H - Math.max(inset, ask.foot))), ...plan.d };
  const own = rowsOf(sheet.facts, as ?? plan, ask, inset, span);
  if (own === null) return d;
  const { y, high, rows, pad, up, down } = own;
  const { first } = sidesOf(sheet.facts, plan);
  /** A column's keys: `past`: it goes on beyond the rows' ends. */
  const column = (cx: number, cw: number, cols: number, past: boolean) => {
    const grid = new Grid({ x: cx, y, w: cw, h: high }, cols, rows, dpr, pad);
    return (col: number, row: number, wide: number, n: number): Box => {
      const b = grid.at(col, row, wide, n);
      const [more, less] = [past && row === 0 ? up : 0, past && row + n === rows ? down : 0];
      return { ...b, y: b.y - more, h: b.h + more + less };
    };
  };
  const mine = column(lx, lw, head, as !== null);
  const other = column(rx, rw, 1, true);
  if (as === null && lost !== null) sheet.axis = W - rx - rw / 2;
  if (as === null && plan.round !== null) sheet.axis = lx + lw / 2;
  rim.left.forEach((key, i) => {
    sheet.cap(key, mine(i % head, Math.floor(i / head), 1, 1));
  });
  let from = first;
  shares(
    rows - PAD_ROWS - first,
    left.map(() => 0),
  ).forEach((n, i) => {
    sheet.cap(left[i], mine(0, from, head, n));
    from += n;
  });
  sheet.pad(mine(0, rows - PAD_ROWS, head, PAD_ROWS));
  // the layout's own key is at the right one's foot, as high as the five-way key where that is lower than two of the
  // others; what the column goes on beyond that one is enough for it with a half of that, and the key over it has the
  // other half. Of the others those with the longest names have a row more
  const low = pad < rowsHigh(PAD_ROWS, FINGER) ? PAD_ROWS : 1;
  const start = lost?.at === "head" ? 1 : 0;
  const last = lost?.at === "foot" ? rows - low : rows;
  const least = last === rows ? low : 1;
  const halved = least > 1 && (pad - G) / PAD_ROWS + down >= FINGER - G;
  const named = shares(
    last - start - rim.right.length - least,
    right.map((key) => {
      const info = keyInfo(names[key] ?? "");
      return (info?.line ?? info?.label ?? "").length;
    }),
  ).map((n, i, all) => (halved && i === all.length - 1 ? n + 1 : n));
  let row = start;
  const boxes = [...rim.right.map(() => 1), ...named, halved ? least - 1 : least].map((n, i, all) => {
    // the tab's row
    const [more, less] = as === null ? [0, 0] : [i === 0 ? start : 0, i === all.length - 1 ? rows - last : 0];
    row += n;
    return other(0, row - n - more, 1, n + more + less);
  });
  // what the layout's own key still has more than the one over it, which is pressed more often, is for both
  const foot = boxes.length - 1;
  const half = at(((boxes[foot]?.h ?? 0) - (boxes[foot - 1]?.h ?? 0)) / 2);
  const by = half >= APART ? half : 0;
  boxes.forEach((box, i) => {
    if (i === foot) sheet.swap = { ...box, y: box.y + by, h: box.h - by };
    else sheet.cap([...rim.right, ...right][i], i === foot - 1 ? { ...box, h: box.h + by } : box);
  });
  return d;
}

/** A phone without a keyboard on a stage sideways with its keys at both sides of its display; `as`: as for `sided`. */
function besidePad(facts: CloseUpFacts, ask: CloseUpAsk, as: Sided | null = null): Sided | null {
  const { w: all, h, dpr, foot } = ask;
  const wide = facts.display.w / facts.display.h;
  const fits: Fits = (most) => {
    const w = whole(Math.min(most.w, wide * most.h), dpr);
    return { w, h: w / wide };
  };
  // a tab that lies beside the stage takes nothing of it
  const corner = ask.corner !== null && ask.corner.w > 0 ? ask.corner : null;
  // between its keys the display has the tab's end of the stage too: they go round it; and all of the stage's height but
  // for the glass's line
  const high = h - EDGE - Math.max(EDGE, foot * LINE_OF_GLASS);
  const [w, end] = [all - 2 * BESIDE.edge, h - Math.max(EDGE, foot)];
  const stage = { ...BESIDE, w, h: high, top: EDGE, end, least: BESIDE_LEAST };
  return sided(facts, stage, corner, fits, as);
}

/** The parts of a five-way key in a row under the display, side by side, where the row has a finger's width for each. */
const FLAT = 5;
const FLAT_WIDE = FLAT * (FINGER - G);

/** What a stage has free for a display over a row of keys `low` high, and for that row: each goes round the tab's corner
 *  only where it lies at its height. */
function belowRoom(facts: CloseUpFacts, ask: CloseUpAsk, low: number) {
  const { w: all, h, dpr, ends, corner } = ask;
  const [top, end] = [EDGE, h - Math.max(EDGE, ask.foot)];
  const wide = facts.display.w / facts.display.h;
  const within = (from: number, to: number) => {
    const own = corner !== null && corner.w > 0 && corner.y < to && corner.y + corner.h > from ? corner : null;
    const at = own !== null && atRight(own, all);
    const left = Math.max(EDGE, own === null || at ? 0 : ends[0]);
    return { x: left, w: all - left - Math.max(EDGE, at ? ends[1] : 0) };
  };
  const foot = end - low - G;
  const over = within(top, foot);
  const w = whole(Math.min(over.w, (foot - top) * wide), dpr);
  return { top, end, over, row: within(end - low, end), d: { w, h: w / wide } };
}

/** How the keys lie under a wide display: in one row, the five-way key's parts side by side in it (`flat`), where the
 *  stage is wide enough for that with the page's bar shown too; else that key as it always is, the row as low as this
 *  leaves it; else in two rows. `sides`: the same keys at the display's sides, if they have that choice: the row is from
 *  column to column then, and has the key that puts them there. */
function belowPad(facts: CloseUpFacts, ask: CloseUpAsk, sides: Sided | null) {
  const { left, right, rim } = facts;
  const keys = [...left, ...rim.left, ...rim.right, ...right];
  const n = keys.length + (sides === null ? 0 : 1);
  const open = { ...ask, ...ask.open };
  const wide = Math.min(belowRoom(facts, open, FINGER - G).row.w, open.w - ask.bar - 2 * EDGE);
  const flat = wide >= FLAT_WIDE + n * FINGER;
  const rows = flat || wide >= PAD_LEAST + n * FINGER ? 1 : 2;
  const least = flat ? FINGER - G : rows === 1 ? PAD_LOW : rowsHigh(rows, FINGER);
  return { ...belowRoom(facts, ask, least), least, flat, rows, keys };
}

/** The place of that row and of the display over it, together in the middle of the stage's height: as low as a finger
 *  allows where the height limits the display, higher where the width does and there is more. */
function belowSpan({ top, end, d, least, rows }: ReturnType<typeof belowPad>, dpr: number): Span & { row: Box["y"] } {
  const at = (v: number) => Math.round(v * dpr) / dpr;
  const high = whole(Math.max(least, Math.min(rowsHigh(rows, LINE + G), end - top - G - d.h)), dpr);
  const from = at(top + Math.max(0, end - top - G - d.h - high) / 2);
  const row = Math.min(at(from + d.h + G), whole(end - high, dpr));
  return { top: from, row, foot: row + high };
}

/** A phone with a wide display and no keyboard, sideways, its keys under the display. `span`: where both are with the
 *  page's bar hidden; as the bar comes the row stays where it is, and the display over it. */
function layBelow(
  sheet: Sheet,
  room: ReturnType<typeof belowPad>,
  span: ReturnType<typeof belowSpan>,
  sides: Sided | null,
  ask: CloseUpAsk,
): Box {
  const { over, d, flat, rows, keys } = room;
  const { dpr } = ask;
  const at = (v: number) => Math.round(v * dpr) / dpr;
  const y0 = span.row - G - d.h;
  const box = { x: at(over.x + (over.w - d.w) / 2), y: y0 < span.top + 1 ? span.top : at(y0), ...d };
  const [y, high] = [span.row, span.foot - span.row];
  // from side to side of the stage, or from column to column, each key as wide as a part of the five-way one
  const parts = flat ? FLAT : rows === 1 ? PAD_LEAST / FINGER : PAD_ROWS;
  const columns = sides === null ? null : columnsOf(sides, ask);
  let from = room.row.x;
  let to = from + room.row.w;
  if (columns !== null) {
    // the columns stand nearer to the stage's ends than a row does
    const ends = [from > EDGE ? from : BESIDE.edge, ask.w - to > EDGE + 0.01 ? to : ask.w - BESIDE.edge] as const;
    if ((sides?.aside ?? 0) === 0) from = Math.max(ends[0], columns.left);
    to = Math.min(ends[1], columns.right + columns.rw);
  }
  const cols = Math.ceil((keys.length + (columns === null ? 0 : 1)) / rows);
  if (columns === null) {
    const w = whole(Math.min(to - from, (cols + parts) * LINE_MOST - G), dpr);
    from = at(from + (to - from - w) / 2);
    to = from + w;
  } else if (rows === 1) {
    // the layout's own key as wide as at the display's side, or as the others leave it
    const least = (flat ? FLAT_WIDE : PAD_LEAST) + keys.length * FINGER;
    const w = whole(Math.min(columns.rw, to - from - G - least), dpr);
    sheet.swap = { x: to - w, y, w, h: high };
    to -= w + G;
  }
  const each = columns !== null && rows === 1 ? keys.length : cols;
  const all = each + parts;
  const w = to - from;
  const pad = Math.max(PAD_LEAST, flat ? (FLAT * (w - each * G)) / all : ((w + G) * parts) / all - G);
  const first = { x: at(from), y, w: at(pad), h: high };
  if (flat) sheet.flat(first);
  else sheet.pad(first);
  const x = first.x + first.w + G;
  const grid = new Grid({ x, y, w: to - x, h: high }, each, rows, dpr);
  keys.forEach((key, i) => {
    sheet.cap(key, grid.at(i % each, Math.floor(i / each)));
  });
  if (columns !== null && rows > 1) sheet.swap = grid.at(each - 1, rows - 1);
  // the tab's sign stays where the column at the display's side has it
  if (columns !== null && ask.corner !== null && ask.corner.w > 0 && atRight(ask.corner, ask.w))
    sheet.axis = ask.w - columns.right - columns.rw / 2;
  return box;
}

/** A phone with a wide display and no keyboard, sideways: its keys at both sides of the display as on its case, or under
 *  it, as the person has chosen, else whichever leaves the display the larger. A stage too small for the first has the
 *  second alone. */
function widePad(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { open, dpr } = ask;
  const { facts } = sheet;
  const bare = open === null ? ask : { ...ask, ...open, open: null };
  const as = besidePad(facts, bare);
  const under = belowPad(facts, bare, as);
  const span = belowSpan(under, dpr);
  const beside = ask.keysAt === null ? as !== null && as.d.w >= under.d.w : ask.keysAt === "beside";
  const sides = open === null ? as : besidePad(facts, ask, as);
  if (beside && as !== null && sides !== null)
    return { ...done(besides(face, sheet, sides, ask, EDGE, span, open === null ? null : as)), keysAt: "beside" };
  const room = open === null ? under : belowPad(facts, ask, as);
  return { ...done(layBelow(sheet, room, span, as === null ? null : (sides ?? as), ask)), keysAt: "below" };
}

/** The same phone on an upright page: the display in the middle of what the keys at its foot leave. These are as on its
 *  case, in rows of one height: those of the edges over the others, the five-way key over those left of the display, those
 *  right of it at the other side. */
function uprightPad(_: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { facts } = sheet;
  const { left, right, rim } = facts;
  const edges = [...rim.left, ...rim.right];
  const rows = 1 + right.length;
  const from = EDGE + ((ask.w - 2 * EDGE) * facts.display.h) / facts.display.w;
  const grid = atFoot(ask, 4, rows, from, UP_ROW);
  sheet.row(edges, grid, 0, 0, 4 / edges.length);
  sheet.pad(grid.at(0, 1, 2, rows - 2));
  sheet.row(left, grid, 0, rows - 1, 2 / left.length);
  right.forEach((key, i) => {
    sheet.cap(key, grid.at(2, 1 + i, 2));
  });
  return done(amid(facts, grid, ask));
}

/** The scene of a close up, which the pointer's part of the page reads: one item, the phone, its keys where they are
 *  shown, and its display as it is seen (`display`: at Fit), with those of its words that are. */
export function closeUpScene(
  facts: CloseUpFacts,
  layout: CloseUpLayout,
  scale: number,
  dpr: number,
  display: DisplaySeen = { whole: layout.display, seen: layout.display },
): Scene {
  const { w, h } = layout;
  const { whole, seen } = display;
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
            box: seen,
            whole,
            centre: [seen.x + seen.w / 2, seen.y + seen.h / 2],
            exact: null,
            rotate: 0,
          },
        ],
        places: layout.keys.flatMap(({ key, look, shape, part }) => {
          if (look !== "word" || part === undefined) return [{ key, shape }];
          const shown = within(partBox(facts, part, whole), seen);
          return shown === null ? [] : [{ key, shape: { rect: shown } }];
        }),
        picture: null,
      },
    ],
    anchor: 0,
  };
}
