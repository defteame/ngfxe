// SPDX-License-Identifier: MPL-2.0
// Wave messaging, illustrated: what the Fun Shell's twelve LEDs would draw in the air, as the emulator's own
// illustration (on a real cover its own processor and application do this; neither is in the phone's firmware). A text
// of at most 15 characters (the cover's guide), in the emulator's own font (ten rows on the twelve LEDs, a blank one
// above and below), played as columns across a swing; each column belongs to a place in the air, so the stroke back
// reads alike, and the long exposure is what a camera open over one stroke would take.
//
// On the phone's picture the strip is the face's drawn lights (`Face.drawn_lights`: the twelve LEDs top to bottom,
// nothing of the machine's) at the places a cover-wearing view gives them. The lights' second hub carries the swing's
// column to the stage's glow layers (`ViewLights.tsx`), and the dialog draws that view's strip, cut from its picture.

import type {
  DrawnLight,
  Face,
  FaceLight,
  LightsReport,
  Skin,
  SkinLight,
  SkinOutline,
  SkinView,
} from "../../core/types";
import { outlineMiddle } from "../skin/outline";

export const LEDS = 12;
/** The longest text (the Fun Shell's user guide). */
export const MAX_CHARS = 15;

/** The emulator's own font: each glyph's ten rows, top to bottom, `#` lit, `/` between rows. */
const FONT: Readonly<Record<string, string>> = {
  A: "..##../.#..#./#....#/#....#/#....#/######/#....#/#....#/#....#/#....#",
  B: "#####./#....#/#....#/#....#/#####./#....#/#....#/#....#/#....#/#####.",
  C: ".####./#....#/#...../#...../#...../#...../#...../#...../#....#/.####.",
  D: "####../#...#./#....#/#....#/#....#/#....#/#....#/#....#/#...#./####..",
  E: "######/#...../#...../#...../#####./#...../#...../#...../#...../######",
  F: "######/#...../#...../#...../#####./#...../#...../#...../#...../#.....",
  G: ".####./#....#/#...../#...../#...../#..###/#....#/#....#/#....#/.####.",
  H: "#....#/#....#/#....#/#....#/######/#....#/#....#/#....#/#....#/#....#",
  I: "###/.#./.#./.#./.#./.#./.#./.#./.#./###",
  J: "...###/....#./....#./....#./....#./....#./....#./#...#./#...#./.###..",
  K: "#....#/#...#./#..#../#.#.../##..../#.#.../#..#../#...#./#....#/#....#",
  L: "#...../#...../#...../#...../#...../#...../#...../#...../#...../######",
  M: "#.....#/##...##/#.#.#.#/#..#..#/#.....#/#.....#/#.....#/#.....#/#.....#/#.....#",
  N: "#....#/##...#/##...#/#.#..#/#.#..#/#..#.#/#..#.#/#...##/#...##/#....#",
  O: ".####./#....#/#....#/#....#/#....#/#....#/#....#/#....#/#....#/.####.",
  P: "#####./#....#/#....#/#....#/#####./#...../#...../#...../#...../#.....",
  Q: ".####./#....#/#....#/#....#/#....#/#....#/#..#.#/#...#./#...##/.###.#",
  R: "#####./#....#/#....#/#....#/#####./#.#.../#..#../#...#./#....#/#....#",
  S: ".####./#....#/#...../#...../.####./.....#/.....#/.....#/#....#/.####.",
  T: "#######/...#.../...#.../...#.../...#.../...#.../...#.../...#.../...#.../...#...",
  U: "#....#/#....#/#....#/#....#/#....#/#....#/#....#/#....#/#....#/.####.",
  V: "#.....#/#.....#/#.....#/.#...#./.#...#./.#...#./..#.#../..#.#../...#.../...#...",
  W: "#.....#/#.....#/#.....#/#.....#/#.....#/#..#..#/#..#..#/#.#.#.#/##...##/#.....#",
  X: "#....#/#....#/.#..#./.#..#./..##../..##../.#..#./.#..#./#....#/#....#",
  Y: "#.....#/#.....#/.#...#./..#.#../...#.../...#.../...#.../...#.../...#.../...#...",
  Z: "######/.....#/....#./...#../..#.../..#.../.#..../#...../#...../######",
  "0": ".####./#....#/#...##/#..#.#/#..#.#/#.#..#/#.#..#/##...#/#....#/.####.",
  "1": "..#./.##./#.#./..#./..#./..#./..#./..#./..#./####",
  "2": ".####./#....#/.....#/.....#/....#./...#../..#.../.#..../#...../######",
  "3": ".####./#....#/.....#/.....#/..###./.....#/.....#/.....#/#....#/.####.",
  "4": "....#./...##./..#.#./.#..#./#...#./######/....#./....#./....#./....#.",
  "5": "######/#...../#...../#####./.....#/.....#/.....#/.....#/#....#/.####.",
  "6": ".####./#....#/#...../#...../#####./#....#/#....#/#....#/#....#/.####.",
  "7": "######/.....#/.....#/....#./...#../..#.../..#.../..#.../..#.../..#...",
  "8": ".####./#....#/#....#/#....#/.####./#....#/#....#/#....#/#....#/.####.",
  "9": ".####./#....#/#....#/#....#/#....#/.#####/.....#/.....#/#....#/.####.",
  " ": "..../..../..../..../..../..../..../..../..../....",
  ".": "././././././././#/#",
  ",": "../../../../../../../../.#/#.",
  "!": "#/#/#/#/#/#/#/././#",
  "?": ".####./#....#/.....#/.....#/....#./...#../..#.../..#.../....../..#...",
  "-": "...../...../...../...../#####/...../...../...../...../.....",
  ":": "./././#/#/././#/#/.",
  "'": "#/#/#/././././././.",
  "+": "...../...../..#../..#../#####/..#../..#../...../...../.....",
  "=": "...../...../...../#####/...../...../#####/...../...../.....",
  "/": ".....#/.....#/....#./....#./...#../..#.../.#..../.#..../#...../#.....",
  "(": "..#/.#./#../#../#../#../#../#../.#./..#",
  ")": "#../.#./..#/..#/..#/..#/..#/..#/.#./#..",
  "*": "......./......./#..#..#/.#.#.#./..###../.#.#.#./#..#..#/......./......./.......",
  "#": ".#..#./.#..#./######/.#..#./.#..#./.#..#./######/.#..#./.#..#./......",
  "@": ".#####./#.....#/#..##.#/#.#.#.#/#.#.#.#/#.#.#.#/#..###./#....../#.....#/.#####.",
  "&": ".##.../#..#../#..#../.##.../.#..../#.#..#/#..#.#/#...#./#...##/.###.#",
  "♥": ".##...##./#..#.#..#/#...#...#/#.......#/#.......#/.#.....#./..#...#../...#.#.../....#..../.........",
};

/** The rows of `ch`'s glyph, or `undefined` where the font has none. */
function glyph(ch: string): readonly string[] | undefined {
  const g = FONT[ch];
  return g === undefined ? undefined : g.split("/");
}

/** The text as the strip can draw it: upper case, unknown characters as `?`, at most MAX_CHARS. */
export function fitText(text: string): string {
  return Array.from(text.toUpperCase())
    .map((ch) => (FONT[ch] === undefined ? "?" : ch))
    .slice(0, MAX_CHARS)
    .join("");
}

/** The columns of `text` (`fitText`'s): each a mask of the LEDS LEDs, bit 0 the top, the glyphs on LEDs 1 to 10, a
 *  blank column between glyphs. */
export function columns(text: string): number[] {
  const out: number[] = [];
  for (const ch of fitText(text)) {
    const rows = glyph(ch);
    if (rows === undefined) continue;
    if (out.length > 0) out.push(0);
    const width = rows[0]?.length ?? 0;
    for (let c = 0; c < width; c++) {
      let mask = 0;
      rows.forEach((row, r) => {
        if (row[c] === "#") mask |= 1 << (r + 1);
      });
      out.push(mask);
    }
  }
  return out;
}

export function lit(mask: number, led: number): boolean {
  return ((mask >> led) & 1) === 1;
}

/** The share of a stroke the text is laid across, its middle: the swing's ends, where the strip slows and turns, stay
 *  dark. */
export const SPAN = 0.8;

/** The column the strip shows at `x` (0 the left end of the swing as seen, 1 the right) for a text of `n` columns laid
 *  across the stroke's middle SPAN. A column belongs to a place in the air, so the stroke back lights it at the same
 *  place (the columns in reverse order). `null` outside the text, or for an empty one. */
export function columnAt(n: number, x: number): number | null {
  if (n === 0) return null;
  const at = (x - (1 - SPAN) / 2) / SPAN;
  return at < 0 || at >= 1 ? null : Math.floor(at * n);
}

/** The long exposure of one stroke (the still, and what reduced motion shows): every lit LED as `(column, led)`. */
export function exposure(text: string): { width: number; dots: [number, number][] } {
  const cols = columns(text);
  const dots: [number, number][] = [];
  cols.forEach((mask, c) => {
    for (let led = 0; led < LEDS; led++) if (lit(mask, led)) dots.push([c, led]);
  });
  return { width: cols.length, dots };
}

/** A stroke's time when a key drives the swing, seconds: a brisk wave of the hand. */
const STROKE_S = 0.35;

/** The swing after `dt` seconds of ← or → (`way`: -1 leftwards, +1 rightwards, from `x`): a stroke in STROKE_S, turning
 *  at each end, like a hand waving while the key is held. */
export function keySwing(x: number, way: 1 | -1, dt: number): { x: number; way: 1 | -1 } {
  let at = x + (way * dt) / STROKE_S;
  let w = way;
  // a long step folds back and forth until it lands inside
  for (let i = 0; i < 8 && (at > 1 || at < 0); i++) {
    if (at > 1) {
      at = 2 - at;
      w = -1;
    } else {
      at = -at;
      w = 1;
    }
  }
  return { x: Math.min(1, Math.max(0, at)), way: w };
}

/** How the device's sideways acceleration (m/s²) moves the strip: a brisk wave of the device makes a full stroke. */
const MOTION_GAIN = 0.35;
/** The share of its speed the strip keeps over a second without a push. */
const MOTION_DAMP = 0.02;

/** The strip after `dt` seconds of sideways acceleration `a` (m/s², positive rightwards as the device's back is seen),
 *  from place `x` and speed `v` (strokes a second): integrated and damped, held at the ends. */
export function motionSwing(x: number, v: number, a: number, dt: number): { x: number; v: number } {
  let speed = (v + a * MOTION_GAIN * dt) * Math.pow(MOTION_DAMP, dt);
  let at = x + speed * dt;
  if (at > 1 || at < 0) {
    at = Math.min(1, Math.max(0, at));
    speed = 0;
  }
  return { x: at, v: speed };
}

/** The face's drawn lights as the lights' hub and glow layers take them (`../lights/lights.ts`): each one LED on the
 *  phone's back, in its own colour, never a signal (the Phone lights stage is the machine's lights'). */
export function drawnAsLights(drawn: readonly DrawnLight[]): FaceLight[] {
  return drawn.map((d) => ({
    id: d.id,
    kind: d.kind,
    group: d.group,
    leds: 1,
    rgb: d.rgb ?? null,
    edge: "back",
    from: 0,
    to: 0,
    signals: false,
  }));
}

/** The face as the drawn lights' glow layers see it: its lights the drawn ones. */
export function drawnFace(face: Face): Face {
  return { ...face, lights: drawnAsLights(face.drawn_lights ?? []) };
}

/** The strip: a cover's drawn lights, top to bottom, by index in the face's drawn list; at most LEDS. */
export function strip(face: Face): number[] {
  const out: number[] = [];
  (face.drawn_lights ?? []).forEach((d, i) => {
    if (d.kind === "cover" && out.length < LEDS) out.push(i);
  });
  return out;
}

/** The drawn lights' levels for column mask `mask` (percent, drawn order): LED `k` lit where bit `k` is, every other
 *  drawn light dark. */
export function stripLevels(face: Face, mask: number): LightsReport {
  const n = face.drawn_lights?.length ?? 0;
  const levels = Array.from({ length: n }, () => ({ now: 0, peak: 0, mean: 0 }));
  strip(face).forEach((i, k) => {
    if (lit(mask, k)) levels[i] = { now: 100, peak: 100, mean: 100 };
  });
  return { levels };
}

/** An emitter's middle, picture pixels: its outline's area centroid. */
export function middle(o: SkinOutline): [number, number] {
  return outlineMiddle(o);
}

/** Where the strip is drawn: the first picture look's view that places every LED, its emitters in strip order, and the
 *  part of its picture the strip takes (`[x, y, w, h]`, an LED's pitch around it). `null` where no view places them. */
export function stripView(
  face: Face,
): { skin: Skin; view: SkinView; leds: SkinLight[]; box: [number, number, number, number] } | null {
  const ids = strip(face).map((i) => face.drawn_lights?.[i]?.id ?? "");
  if (ids.length === 0) return null;
  for (const skin of face.skins) {
    if (skin.kind !== "picture") continue;
    for (const view of skin.views) {
      const leds = ids.map((id) => view.lights?.find((l) => l.light === id));
      if (leds.some((l) => l === undefined)) continue;
      const placed = leds as SkinLight[];
      const mids = placed.map((l) => middle(l.outline));
      const xs = mids.map(([x]) => x);
      const ys = mids.map(([, y]) => y);
      const pitch = mids.length > 1 ? (Math.max(...ys) - Math.min(...ys)) / (mids.length - 1) : 24;
      const x0 = Math.max(0, Math.min(...xs) - pitch);
      const y0 = Math.max(0, Math.min(...ys) - pitch);
      const x1 = Math.min(view.size[0], Math.max(...xs) + pitch);
      const y1 = Math.min(view.size[1], Math.max(...ys) + pitch);
      return { skin, view, leds: placed, box: [x0, y0, x1 - x0, y1 - y0] };
    }
  }
  return null;
}
