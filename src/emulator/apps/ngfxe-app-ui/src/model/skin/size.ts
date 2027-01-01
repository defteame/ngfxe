// SPDX-License-Identifier: MPL-2.0
// The phone's size on the stage, a crisp scale (whole device pixels per phone pixel, 1..MAX_SCALE). **Fit**: the
// largest scale at which the phone stands in the stage clear of what floats there (`./scene.ts`'s `fitScale`; one
// size for every pose, but for a communicator's). A phone held sideways, whose wide display takes large steps, and a
// communicator closed (`fitsBetween`) stand between two scales (`betweenFit`): the one size that is not crisp, named by
// what it comes to (`shownTimes`: 1.7×; 0.9× in a stage too small for the least scale). On a phone's screen so does
// every phone that is larger so (`features/phone/stage/fitRoom.ts`'s `largestWay`). **A scale**: at or below the
// fit it is a ceiling (shrinking with the room, back as it returns); above the fit it is kept and the stage scrolls.
// **Real size**: the crisp scale nearest the phone's own size on this screen (the skin's millimetres and
// `./density.ts`), marked ≈ where more than `REAL_CLOSE` off or the density is not measured; never shown larger than
// the fit where the phone would stand in the stage. Kept per phone and per orientation in this browser (`sizeKey`), a
// communicator's per pose too; with none kept, the options' (`PhoneOptions.scale`, 0: Fit). A larger scale waits while
// the window is dragged (`nextScale`).
//
// Close up (`./closeUp.ts`) the size is the display's alone (`Measure.least`), the keys round it stay as they are. It is
// one of these sizes too, kept beside the whole phone's; its Fit is what its place there gives it, and the options say
// nothing of it.

import type { Face } from "../../core/types";
import { clampScale, MAX_SCALE } from "./layout";

/** A size chosen: Fit, Real, or a scale and whether it was above the fit (kept) or not (a ceiling). */
export type Size = "fit" | "real" | { n: number; above: boolean };

/** The real size on this screen: its crisp scale (`n`), its exact scale, and whether the density is measured. */
export interface RealStep {
  n: number;
  exact: number;
  sure: boolean;
}

/** A fit between two crisp scales, or below the least (`./scene.ts`'s `betweenFit`): the scale the display is drawn at,
 *  one above the crisp fit, and the times it comes to as shown, to a tenth, and as it is (`exact`). */
export interface Between {
  n: number;
  times: number;
  exact?: number;
}

/** What the view measured: the fit's crisp scale and, where Fit stands above it, `between`; the largest scale offered
 *  (`./scene.ts`'s `mostScale`; `MAX_SCALE` where not given); the least, where the display alone changes its size (else
 *  1); the real size's step (null: no measured size), whether the stage is tall, and the id of the pose, or of the keys
 *  shown with the display alone, where each has a size of its own. */
export interface Measure {
  fit: number;
  between?: Between;
  most?: number;
  least?: number;
  real: RealStep | null;
  tall: boolean;
  pose?: string;
}

/** How far off its exact scale the real size's step may be and still be called real, not about it (≈). */
const REAL_CLOSE = 0.03;

/** The real size's step for an exact scale (`exact`: device pixels a phone pixel at its own size) on a density that is
 *  (or is not) measured. */
export function realStep(exact: number, sure: boolean): RealStep {
  return { n: clampScale(Math.round(exact)), exact, sure };
}

/** The real size's step kept to the fit where the phone would stand in the stage anyway; larger only where it would
 *  not (the stage then scrolls). */
export function realWithin(real: RealStep | null, fit: number, stands: (n: number) => boolean): RealStep | null {
  if (real === null || real.n <= fit || !stands(real.n)) return real;
  return { ...real, n: fit };
}

/** Whether the real size's step is the phone's own size — measured, and within `REAL_CLOSE` of it. */
export function realNear(r: RealStep): boolean {
  return r.sure && Math.abs(r.n / r.exact - 1) <= REAL_CLOSE;
}

/** A scale chosen with the fit as it is: a ceiling at or below it, kept above it. */
export function chosen(n: number, fit: number): Size {
  const c = clampScale(n);
  return { n: c, above: c > fit };
}

/** Whether a phone has another size in each of its positions: a communicator, closed a phone and open another machine.
 *  Every other phone keeps one size as it opens. */
export function sizedByPose(face: Pick<Face, "form" | "poses">): boolean {
  return face.form === "communicator" && face.poses.length > 1;
}

/** Whether Fit may stand between two crisp scales in a position: on a phone held sideways, whose wide display takes large
 *  steps, and on one with a size of its own in each position. Every other phone stands at a crisp one, but on a phone's
 *  screen. */
export function fitsBetween(face: Pick<Face, "form" | "poses">, pose: number): boolean {
  return face.poses[pose]?.hold === "right" || sizedByPose(face);
}

/** The largest scale offered: the measure's, never below what Fit is drawn at. */
export function mostOf(m: Pick<Measure, "fit" | "between" | "most"> | null): number {
  return m === null ? MAX_SCALE : Math.max(m.most ?? MAX_SCALE, m.between?.n ?? m.fit);
}

/** The scale a size shows at: the fit's (between two scales, the one drawn), the real size's step (the fit where there
 *  is none), a ceiling's at most the fit, a scale chosen above it as chosen; none larger or smaller than is offered. */
export function shownScale(size: Size, m: Pick<Measure, "fit" | "between" | "most" | "least" | "real">): number {
  const fit = m.between?.n ?? m.fit;
  if (size === "fit") return fit;
  if (size === "real") return Math.min(m.real?.n ?? fit, mostOf(m));
  if (size.above) return Math.min(clampScale(size.n), mostOf(m));
  // a fit below the least scale is under every ceiling
  return m.between !== undefined && m.between.times < 1
    ? fit
    : Math.min(Math.max(clampScale(size.n), m.least ?? 1), fit);
}

/** How many times its own pixels Fit shows the display at. */
export function fitTimes(m: Pick<Measure, "fit" | "between">): number {
  return m.between?.times ?? m.fit;
}

/** Whether a size shown at `scale` is the fit between two scales: drawn there and shown smaller. */
export function shownBetween(size: Size, scale: number, m: Pick<Measure, "between" | "real"> | null): boolean {
  if (m?.between?.n !== scale) return false;
  if (typeof size === "object") return !size.above;
  return size === "fit" || m.real === null;
}

/** How many times its own pixels the display is shown at: the scale, or what a fit between two comes to. */
export function shownTimes(size: Size, scale: number, m: Pick<Measure, "between" | "real"> | null): number {
  return shownBetween(size, scale, m) ? (m?.between?.times ?? scale) : scale;
}

/** How many times its own pixels the display is shown at (`from`) and Fit shows it at, not to a tenth: what two fingers
 *  take it to is laid out just as large as they were shown it. */
export function exactTimes(
  size: Size,
  scale: number,
  m: Pick<Measure, "fit" | "between" | "real"> | null,
): { from: number; fit: number } {
  if (m === null) return { from: scale, fit: scale };
  const fit = m.between?.exact ?? fitTimes(m);
  return { from: shownBetween(size, scale, m) ? fit : scale, fit };
}

/** Whether no size is smaller than the one shown at `scale`: the least scale, or the fit below it. */
export function isLeast(size: Size, scale: number, m: Pick<Measure, "between" | "least" | "real"> | null): boolean {
  return shownTimes(size, scale, m) <= (m?.least ?? 1);
}

/** Whether no size is larger than the one shown at `scale`. A fit drawn at the largest scale and shown smaller is not:
 *  that scale whole is. */
export function isMost(
  size: Size,
  scale: number,
  m: Pick<Measure, "fit" | "between" | "most" | "real"> | null,
): boolean {
  return shownTimes(size, scale, m) >= mostOf(m);
}

/** The size a step larger (`1`) or smaller (`-1`) than the one shown at `scale`: the next scale, or Fit where that
 *  stands between the two. */
export function stepped(
  size: Size,
  scale: number,
  m: Pick<Measure, "fit" | "between" | "real"> | null,
  dir: 1 | -1,
): number | "fit" {
  const times = shownTimes(size, scale, m);
  // 1 is no size above a fit below it: it shows the fit
  const next = clampScale(dir > 0 ? Math.max(2, Math.floor(times) + 1) : Math.ceil(times) - 1);
  const fit = m === null ? next : fitTimes(m);
  return fit > Math.min(times, next) && fit < Math.max(times, next) ? "fit" : next;
}

/** The scale shown after a measure: the target at once where it is smaller (the phone never stands larger than its
 *  room) or where it may grow (`grow`: not while the window is dragged, `../../shared/layout/room.ts`'s `midDrag`),
 *  else the one shown now. */
export function nextScale(now: number, target: number, grow: boolean): number {
  return target < now || grow ? target : now;
}

/** The wheel's travel, CSS pixels, that takes one step (a notch of a mouse's wheel is about 100; a trackpad's pinch
 *  is a wheel with Ctrl, a few at each move). */
export const WHEEL_STEP = 60;

/** The size as its control names it: Fit, Real (≈ Real: about it), or the times shown (`N×`, `shownTimes`). */
export function sizeWords(size: Size, shown: number, real: RealStep | null): string {
  if (size === "fit") return "Fit";
  if (size === "real") return real === null ? "Fit" : realNear(real) ? "Real" : "≈ Real";
  return `${shown}×`;
}

/** Where a phone's size is kept in this browser, per orientation of the stage. */
export function sizeKey(phone: string, tall: boolean): string {
  return `ngfxe.size.${phone}.${tall ? "tall" : "wide"}`;
}

/** Whether two measures are of stages (and poses) with a size of their own each. */
export function sameKept(a: Measure | null, b: Measure): boolean {
  return a !== null && a.tall === b.tall && a.pose === b.pose;
}

/** A size as it is kept: `fit`, `real`, `N` (a ceiling) or `N+` (chosen above the fit). */
export function sizeText(size: Size): string {
  if (size === "fit" || size === "real") return size;
  return `${clampScale(size.n)}${size.above ? "+" : ""}`;
}

/** A kept size read back (`sizeText`); null: none, or not one. */
export function sizeOf(text: string | null): Size | null {
  if (text === "fit" || text === "real") return text;
  const m = text === null ? null : /^([1-9]\d?)(\+?)$/.exec(text);
  if (!m) return null;
  const n = Number(m[1]);
  return n > MAX_SCALE ? null : { n, above: m[2] === "+" };
}

/** The size kept in `text`; where a pose has its own (`open=fit closed=3`), that of `pose`. Null: none. */
export function keptSize(text: string | null, pose?: string): Size | null {
  const sizes = (text ?? "").split(" ");
  const own = sizes.find((t) => (pose === undefined ? !t.includes("=") : t.startsWith(`${pose}=`)));
  return sizeOf(own?.slice(pose === undefined ? 0 : pose.length + 1) ?? null);
}

/** `size` as it is kept in place of `text`: that of `pose`, where it has its own, beside the others as they were. */
export function keptText(text: string | null, size: Size, pose?: string): string {
  const own = (t: string) => (pose === undefined ? !t.includes("=") : t.startsWith(`${pose}=`));
  const others = (text ?? "").split(" ").filter((t) => t !== "" && !own(t));
  return [...others, `${pose === undefined ? "" : `${pose}=`}${sizeText(size)}`].join(" ");
}

/** The size a phone's options give (`PhoneOptions.scale`: 0, as large as fits; else a scale, chosen with the fit as
 *  it is). They are the whole phone's: the display alone is as large as fits. */
export function optionsSize(scale: number, m: Pick<Measure, "fit" | "least">): Size {
  return scale === 0 || m.least !== undefined ? "fit" : chosen(scale, m.fit);
}

export function sameMeasure(a: Measure, b: Measure): boolean {
  const r = (x: RealStep | null, y: RealStep | null) =>
    x === null || y === null ? x === y : x.n === y.n && x.exact === y.exact && x.sure === y.sure;
  const keys = ["n", "times", "exact"] as const;
  const between = keys.every((k) => a.between?.[k] === b.between?.[k]);
  const ends = a.most === b.most && a.least === b.least;
  return a.fit === b.fit && between && ends && sameKept(a, b) && r(a.real, b.real);
}

export function sameSize(a: Size, b: Size): boolean {
  return typeof a === "string" || typeof b === "string" ? a === b : a.n === b.n && a.above === b.above;
}
