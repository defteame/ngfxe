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
import { BOARD, boardKey, keyInfo, keyPlaces, navPart, placeOrder, type KeyPlace } from "./keys";
import { seenDisplay } from "./layout";
import { PHONE, type Box, type Scene, type Shape } from "./scene";

/** How the phone held sideways is shown. */
export type Arrangement = "drawn" | "photo" | "whole" | "upright";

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
  /** The keyboard's letters in place of the keys for getting about, where the stage has no room for both. */
  readonly letters: boolean;
  /** The programs' keys in place of the digits. */
  readonly programs: boolean;
  /** The keyboard's picture; null: none. */
  readonly photo: CloseUpPhoto | null;
  /** What stays free at the left and the right end of a phone held sideways, CSS pixels. */
  readonly ends: readonly [number, number];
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
 *  `copy` a drawn key with a copy of it, `arm` and `centre` a five-way key's, `photo`
 *  a place on the keyboard's picture. */
export interface CloseUpKey {
  readonly key: number;
  readonly look: "cap" | "word" | "copy" | "arm" | "centre" | "photo";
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
  /** The key of the layout itself that changes the letters for the keys for getting about, and back; null: all of them
   *  are there. */
  readonly swap: Box | null;
  /** The one that puts the programs' keys in the digits' place for the next press; null: they are there. */
  readonly programs: Box | null;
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

/** The gap between two keys, CSS pixels. */
const G = 4;
/** What a group of keys is further apart from the next. */
const GROUP = 12;
/** The keys held with another one, and how much further from the next key each of the two stands. */
const HELD: ReadonlySet<string> = new Set(BOARD.hold);
const OFF = 3;
/** The pitch of a row of letters: as low as a thumb can bear (5.5 mm), and the most it is given. */
const ROW_LEAST = 33;
const ROW_MOST = 58;
/** The programs' row over the letters of an upright page, and over the other keys of a phone held sideways. */
const PROGRAMS_LOW = 29;
const PROGRAMS = 37;
/** Each of the two rows under it: the least, and the most. */
const ABOUT_ROW = 46;
const ABOUT_ROW_MOST = 96;
/** The height of a row at which a finger has all of them. */
const FINGER = 44;
/** What a wide display keeps free of the page's edge over it, CSS pixels: as at its ends; and of the keys under it. */
const EDGE = 2;
const TO_KEYS = 6;
/** The one line of keys under the display of a phone without a keyboard, the same on every stage that lies. */
const LINE = 76;
/** The keys under a display that is narrower than the stage are as wide as it is, but this at least where there is
 *  room: a program's name fits its key. */
const KEYS_LEAST = 611;
const keysWide = (display: number, stage: number): number => Math.max(display, Math.min(stage, KEYS_LEAST));

const rect = (x: number, y: number, w: number, h: number): Shape => ({
  rect: { x, y, w: Math.max(0, w), h: Math.max(0, h) },
});

/** A close up being laid out. */
class Sheet {
  readonly keys: CloseUpKey[] = [];
  readonly discs: { cx: number; cy: number; r: number; centre: number }[] = [];
  swap: Box | null = null;
  programs: Box | null = null;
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

  /** All the keys of a phone with a five-way key in one line of equal columns: those beside its display, those for a
   *  call and the other edges' (`callKeys`) one over the other, and the five-way key's as arrow keys, up over down, with
   *  its middle at their right. */
  lined(keys: readonly number[], edges: readonly number[], x: number, y: number, w: number, h: number): void {
    const nav = (at: NavAt) => this.facts.nav.filter((k) => k.at === at).map((k) => k.key);
    const pairs = Array.from({ length: Math.ceil(edges.length / 2) }, (_, i) => edges.slice(2 * i, 2 * i + 2));
    const columns = [
      ...keys.map((k) => [k]),
      ...pairs,
      nav("left"),
      [...nav("up"), ...nav("down")],
      nav("right"),
      nav("centre"),
    ].filter((c) => c.length > 0);
    const u = (w - (columns.length - 1) * G) / columns.length;
    columns.forEach((column, i) => {
      this.grid(column, 1, x + i * (u + G), y, u, h);
    });
  }

  /** The key that changes the keys first in their row, and what it leaves of the row. */
  swapIn(x: number, y: number, w: number, h: number, cols: number): { x: number; w: number } {
    const kw = (w - (cols - 1) * G) / cols;
    this.swap = { x, y, w: kw, h };
    return { x: x + kw + G, w: w - kw - G };
  }

  /** The keyboard's rows as the phone has them, from side to side of a box; `programs`: the programs' keys in the first
   *  of these between its two ends. */
  board(x: number, y: number, w: number, h: number, apart = OFF, programs = false): void {
    const { stick } = this.facts;
    const all = this.facts.cells.map((c) => c.cell);
    const across = Math.max(...all.map((c) => c.start + c.width));
    const top = Math.min(...all.map((c) => c.row));
    const rows = Math.max(...all.map((c) => c.row + c.rows)) - top;
    const [u, v] = [(w + G) / across, (h + G) / rows];
    const line = this.facts.cells.filter((c) => c.cell.row === top);
    const between = programs ? line.slice(1, -1) : [];
    const cells = this.facts.cells.filter((c) => !between.includes(c));
    const [one, last] = [between[0]?.cell, between[between.length - 1]?.cell];
    if (one !== undefined && last !== undefined) {
      const n = this.facts.programs.length;
      this.grid(this.facts.programs, n, x + one.start * u, y, (last.start + last.width - one.start) * u - G, v - G);
    }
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

  /** The words' places on the display `d`: the key beside each word is the word itself. */
  words(d: Box): void {
    const { words, display } = this.facts;
    const k = d.w / display.w;
    words.forEach((key, i) => {
      const part = wordPart(this.facts, i);
      this.keys.push({
        key,
        look: "word",
        shape: rect(d.x + part.x * k, d.y + part.y * k, part.w * k, part.h * k),
        part,
      });
    });
  }

  /** The keys for getting about without a letter, two rows high in the columns of the row over them, `pitch` apart: out
   *  of a menu and into it; those held with another; the arrow keys, up over down; on and into; and the five-way key in
   *  the middle of the columns left. */
  about(x: number, y: number, h: number, pitch: number, cols: number): void {
    const { leave, hold, go, arrows } = this.facts;
    const at = (i: number) => x + i * pitch;
    const w = pitch - G;
    this.grid(leave, 1, at(0), y, w, h);
    this.grid(hold, 1, at(1), y, w, h);
    if (arrows.length > 0) this.arrows(at(2), y, 3 * pitch - G, h);
    this.grid(go, 1, at(5), y, w, h);
    const rest = (cols - 6) * pitch - G;
    const p = Math.min(h, rest);
    this.disc(at(6) + (rest - p) / 2, y + (h - p) / 2, p, p);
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

/** Where the display says what the `i`th of the keys beside it does, its own pixels: an equal part of the height of the
 *  columns it keeps for these words. */
export function wordPart({ display, words }: Pick<CloseUpFacts, "display" | "words">, i: number): Box {
  const h = display.h / words.length;
  return { x: display.w - display.commands, y: i * h, w: display.commands, h };
}

/** The keys on the phone's edges as every layout has them, two in a row: the one that takes a call and the one that ends
 *  it, then the others, the one that switches the phone off last. */
export function callKeys(face: Pick<Face, "names">, { edges, power }: Pick<CloseUpFacts, "edges" | "power">): number[] {
  const rank = (k: number) => {
    const mark = keyInfo(face.names[k] ?? "")?.mark;
    return mark === "call" ? 0 : mark === "end" ? 1 : 2;
  };
  return [...[...edges].sort((a, b) => rank(a) - rank(b)), ...power];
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
    swap: sheet.swap,
    programs: sheet.programs,
    photo: sheet.photo,
  });
  const board = facts.cells.length > 0;
  if (ask.arrangement === "upright") return (board ? uprightBoard : uprightPad)(face, sheet, ask, done);
  if (ask.mouse) return large(face, sheet, ask, done);
  const [left, right] = ask.ends;
  return moved((board ? wideBoard : widePad)(face, sheet, { ...ask, w: ask.w - left - right }, done), left);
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
    discs: layout.discs.map((d) => ({ ...d, cx: d.cx + by })),
    swap: layout.swap === null ? null : box(layout.swap),
    programs: layout.programs === null ? null : box(layout.programs),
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

/** A phone with a keyboard, sideways: the display with its words over the keys. */
function wideBoard(_: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, dpr } = ask;
  const H = ask.h - 2 * EDGE;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const n = boardRows(facts);
  const photo = ask.arrangement === "photo" ? ask.photo : null;
  // the display as wide as the stage where the keys under it are no lower than a finger finds them, the letters' rows
  // no lower than a thumb can bear
  const low =
    photo !== null
      ? Math.min(W / photo.wide, Math.max(H - W / wide - 2 * G, H * 0.51))
      : ask.letters
        ? n * ROW_LEAST
        : PROGRAMS + 2 * (G + ABOUT_ROW);
  const dw = whole(Math.min(W, (H - low - (photo === null ? TO_KEYS : 2 * G)) * wide), dpr);
  const dh = dw / wide;
  // a stage with room for a finger's keys in every row has all of them; one with less changes its letters for the keys
  // for getting about
  const gap = photo === null ? TO_KEYS : G;
  const under = H - dh - gap;
  const both = photo === null && under >= (n + 1) * FINGER;
  const pitch = Math.min(ROW_MOST, under / (both ? n + 1 : n));
  const foot =
    photo !== null
      ? low
      : both || ask.letters
        ? pitch * (both ? n + 1 : n)
        : Math.min(under, PROGRAMS + 2 * (G + ABOUT_ROW_MOST));
  // a stage with room to spare keeps display and keys together, in its middle
  const spare = Math.max(0, H - dh - gap - foot);
  const top = EDGE + (spare < 60 ? 0 : spare / 2);
  const d = { x: Math.round(((W - dw) / 2) * dpr) / dpr, y: Math.round(top * dpr) / dpr, w: dw, h: dh };
  sheet.words(d);
  const y = d.y + dh + gap;
  const h = Math.min(foot, H + EDGE - y);
  if (photo !== null) {
    const pw = h * photo.wide;
    const box = { x: Math.max(0, (W - pw) / 2), y, w: pw, h };
    sheet.photo = box;
    for (const { key, ring } of photo.keys)
      sheet.keys.push({
        key,
        look: "photo",
        shape: { polygon: ring.map(([px, py]) => [box.x + px * box.w, box.y + py * box.h]) },
      });
    return done(d);
  }
  const { programs } = facts;
  if (both) {
    // no wider than the keys are high: a letter's key on a large stage
    const w = Math.min(W, pitch * 13 * 1.35);
    const x = (W - w) / 2;
    sheet.grid(programs, programs.length, x, y, w, pitch - G);
    sheet.board(x, y + pitch, w, h - pitch - 1);
    return done(d);
  }
  // the layout's own keys in the first of the columns, the first of them at the same place over the letters and over the
  // other keys
  const cols = programs.length + 1;
  const kw = keysWide(dw, W);
  const x = (W - kw) / 2;
  const pitchX = (kw + G) / cols;
  const own = pitchX - G;
  const rest = kw - pitchX;
  if (ask.letters) {
    const half = (h - G) / 2;
    sheet.swap = { x, y, w: own, h: half };
    sheet.programs = { x, y: y + half + G, w: own, h: half };
    sheet.board(x + pitchX, y, rest, h, OFF, ask.programs);
    return done(d);
  }
  sheet.swap = { x, y, w: own, h: PROGRAMS };
  sheet.grid(programs, programs.length, x + pitchX, y, rest, PROGRAMS);
  sheet.about(x, y + PROGRAMS + G, h - PROGRAMS - G, pitchX, cols);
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
  const rows = facts.cells.length === 0 ? 0 : boardRows(facts);
  const narrow = rows > 0 && W < TWO_ROWS;
  // over the display, between it and its keys, and under them: a full screen's display begins at the glass
  const gaps = pad + 2 * 12;
  const most = { w: W - 2 * pad, h: H - gaps - (rows === 0 ? LINE : narrow ? 2 * LOW + G : LOW_MOST) };
  const s = sized(facts.display, most, dpr, ask.bare);
  const under = H - s.h - gaps;
  const pitch = Math.min(MOUSE_ROW_MOST, (under + G) / (rows + 1));
  const all = rows > 0 && pitch >= MOUSE_ROW;
  const two = rows > 0 && !all && (narrow || under >= 2 * LOW + G);
  const low = rows === 0 ? LINE : Math.min(LOW_MOST, two ? (under - G) / 2 : under);
  const foot = all ? (rows + 1) * pitch - G : two ? 2 * low + G : low;
  const spare = H - s.h - foot - 12 - (ask.bare ? 12 : 0);
  const at = (n: number) => Math.round(n * dpr) / dpr;
  const x = at((W - s.w) / 2);
  const y = at(Math.max(pad, spare / 2));
  const d = { x, y, ...s };
  sheet.words(d);
  const w = keysWide(Math.min(s.w, W - 24), W - 24);
  const [kx, ky] = [(W - w) / 2, y + s.h + 12];
  if (rows === 0) {
    sheet.lined([...facts.left, ...facts.right], callKeys(face, facts), kx, ky, w, low);
    return done(d);
  }
  const { programs } = facts;
  if (all) {
    sheet.grid(programs, programs.length, kx, ky, w, pitch - G);
    // a mouse hits what it points at: every key on one grid
    sheet.board(kx, ky + pitch, w, foot - pitch, 0);
    return done(d);
  }
  const cells = (...names: readonly string[]) =>
    names.flatMap((name) => facts.cells.filter((c) => c.name === name).map((c) => c.key));
  const middle = facts.nav.filter((k) => k.at === "centre").map((k) => k.key);
  const others = [
    [...facts.leave, ...cells(BOARD.chr, BOARD.ctrl)],
    [...facts.arrows, ...middle],
    cells(...BOARD.line),
  ];
  if (two) {
    sheet.grid(programs, programs.length, kx, ky, w, low);
    sheet.groups(others, 1, kx, ky + low + G, w, low);
  } else sheet.groups([programs, ...others], 1.6, kx, ky, w, low);
  return done(d);
}

/** An upright page: the height of a row of keys, and of each of the two beside its five-way key; a row's of a phone
 *  without a keyboard, which has fewer. */
const UP_ROW = 44;
const UP_ABOUT = 66;
const UP_PAD_ROW = 52;
/** The height a row of letters is given before the five-way key over them takes more than its least. */
const LETTERS_ROW = 32;
const RING_LEAST = 60;

/** A phone with a keyboard on an upright page: the display across the top, the keys at its foot for a thumb, what is
 *  free between them. From the foot up: the ways out of a menu and the arrow keys beside the five-way key; the keys
 *  held with another and those that go on; the programs'; and the display's words again on keys of their own. With the
 *  letters these are under all the others. */
function uprightBoard(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr } = ask;
  const { facts } = sheet;
  const d = across(facts, W, dpr);
  const x = EDGE;
  const w = W - 2 * EDGE;
  const room = H - EDGE - d.h - TO_KEYS;
  const n = facts.words.length;
  const words = (y: number, h: number) => {
    const kw = (w - (n - 1) * G) / n;
    facts.words.forEach((key, i) => {
      sheet.keys.push({
        key,
        look: "copy",
        shape: rect(x + i * (kw + G), y, kw, h),
        part: wordPart(facts, i),
      });
    });
  };
  /** The ways out of a menu, the arrow keys and the five-way key, `p` high. */
  const about = (y: number, p: number) => {
    const u = (w - p - 4 * G) / 4;
    sheet.grid(facts.leave, 1, x, y, u, p);
    sheet.arrows(x + u + G, y, 3 * u + 2 * G, p);
    sheet.disc(x + w - p, y, p, p);
  };
  if (ask.letters) {
    const kh = Math.min(UP_ROW, H * 0.09);
    // on a low page the letters' rows come first
    const over = room - kh - 4 * G - PROGRAMS_LOW - NARROW.length * LETTERS_ROW;
    const p = Math.max(RING_LEAST, Math.min(2 * UP_ABOUT + G, w * 0.38, over));
    const line = PROGRAMS_LOW + G;
    const left = room - kh - p - line - 3 * G;
    const h = Math.min(left, NARROW.length * ROW_MOST - G);
    let y = H - EDGE - h;
    narrow(sheet, x, y, w, h);
    y -= line + G;
    const rest = sheet.swapIn(x, y, w, line, 7);
    sheet.worded(facts.programs, face.names, rest.x, y, rest.w, line);
    y -= p + G;
    about(y, p);
    words(y - kh - G, kh);
    return done(d);
  }
  const cols = 4;
  const lines = Math.ceil(facts.programs.length / cols);
  // all of them lower together where the page is
  const k = Math.min(1, (room - (lines + 2) * G) / ((lines + 2) * UP_ROW + 2 * UP_ABOUT + G));
  const row = UP_ROW * k;
  const p = (2 * UP_ABOUT + G) * k;
  let y = H - EDGE - p;
  about(y, p);
  y -= row + G;
  const more = [...facts.hold, ...facts.go];
  const rest = sheet.swapIn(x, y, w, row, more.length + 1);
  sheet.grid(more, more.length, rest.x, y, rest.w, row);
  y -= lines * (row + G);
  sheet.grid(facts.programs, cols, x, y, w, lines * (row + G) - G);
  words(y - row - G, row);
  return done(d);
}

/** The display across the top of an upright page. */
function across(facts: CloseUpFacts, W: number, dpr: number): Box {
  const w = whole(W - 2 * EDGE, dpr);
  return { x: EDGE, y: EDGE, w, h: (w * facts.display.h) / facts.display.w };
}

/** The letters in rows of ten. */
function narrow(sheet: Sheet, x: number, y: number, w: number, h: number): void {
  const u = (w + G) / 10;
  const v = Math.min(ROW_MOST, (h + G) / NARROW.length);
  NARROW.forEach((row, j) => {
    let at = 0;
    for (const [name, wide] of row) {
      const key = sheet.facts.cells.find((c) => c.name === boardKey(name))?.key;
      sheet.cap(key, x + at * u, y + j * v, wide * u - G, v - G);
      at += wide;
    }
  });
}

/** A phone with a wide display and no keyboard, sideways: all its keys in one line under the display, in one order,
 *  whatever the stage's shape. */
function widePad(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr } = ask;
  const { facts } = sheet;
  const wide = facts.display.w / facts.display.h;
  const dw = whole(Math.min(W, wide * (H - 2 * EDGE - TO_KEYS - LINE)), dpr);
  const dh = dw / wide;
  const top = (H - dh - TO_KEYS - LINE) / 2;
  const d = { x: Math.round(((W - dw) / 2) * dpr) / dpr, y: Math.round(top * dpr) / dpr, w: dw, h: dh };
  const kw = keysWide(dw, W);
  sheet.lined([...facts.left, ...facts.right], callKeys(face, facts), (W - kw) / 2, d.y + dh + TO_KEYS, kw, LINE);
  return done(d);
}

/** The same phone on an upright page: the display across the top, the keys at its foot for a thumb. From the foot up:
 *  the five-way key between those for a call, then the keys beside the display, three in a row. */
function uprightPad(face: Names, sheet: Sheet, ask: CloseUpAsk, done: Done): CloseUpLayout {
  const { w: W, h: H, dpr } = ask;
  const { facts } = sheet;
  const d = across(facts, W, dpr);
  const x = EDGE;
  const w = W - 2 * EDGE;
  const edges = callKeys(face, facts);
  const [one, two] = [edges.filter((_, i) => i % 2 === 0), edges.filter((_, i) => i % 2 === 1)];
  const keys = [...facts.left, ...facts.right];
  const cols = 3;
  const lines = Math.ceil(keys.length / cols);
  const room = H - EDGE - d.h - TO_KEYS;
  const k = Math.min(1, (room - lines * G) / (lines * UP_PAD_ROW + 2 * UP_ABOUT + G));
  const p = (2 * UP_ABOUT + G) * k;
  const side = (w - p - 2 * G) / 2;
  let y = H - EDGE - p;
  sheet.grid(one, 1, x, y, side, p);
  sheet.disc(x + side + G, y, p, p);
  sheet.grid(two, 1, x + w - side, y, side, p);
  y -= lines * (UP_PAD_ROW * k + G);
  sheet.grid(keys, cols, x, y, w, lines * (UP_PAD_ROW * k + G) - G);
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
