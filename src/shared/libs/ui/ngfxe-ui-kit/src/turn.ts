// SPDX-License-Identifier: MPL-2.0
// How a device is held (`./frame.ts` lays the page out by it), by gravity in the plane of the glass (`./gravity.ts`): a
// rule alone, no browser in it.
//
// It is held upright or on one of its sides, and is taken for another way only once it is well there and stays: flat on
// a table, on its head, on its way over, or over somebody on their back it says nothing, and what was said last holds.
// The limits are those of Android's own rule for turning the screen, as far as it gives them.

/** A quarter turn of the page that has it upright for who holds the device on its side: 90 with the device's top to the
 *  left, -90 with its top to the right, degrees as in CSS. */
export type Side = 90 | -90;

/** How a device is held: upright (0), or on a side. */
export type Way = 0 | Side;

/** The way most people turn a phone on its side: its top to the left. */
export const USUAL: Side = 90;

/** Where down is, in shares of gravity along the device's own axes: to the glass's right edge, to its top, out of the
 *  glass towards who looks at it. */
export interface Down {
  readonly x: number;
  readonly y: number;
  readonly z: number;
}

/** What the rule keeps from one reading to the next. */
export interface Hold {
  /** How the device is held. */
  readonly way: Way;
  /** The side it is on, or was on last. */
  readonly side: Side;
  /** Gravity, smoothed; null before the first reading and after a gap. */
  readonly down: Down | null;
  /** When it was read last, ms. */
  readonly read: number;
  /** Another way that it says, and since when, ms; null while it doesn't. */
  readonly other: { readonly way: Way; readonly since: number } | null;
  /** No reading has counted yet: the first one does at once. */
  readonly fresh: boolean;
}

export const holdOn = (side: Side): Hold => ({ way: 0, side, down: null, read: 0, other: null, fresh: true });

/** Flatter than this it says nothing: the share of gravity in the glass's plane, 25 degrees out of the flat. */
const FLAT = 0.42;
/** Nor does a glass that looks down by more than 25 degrees, over somebody on their back. */
const OVER = 0.42;
/** How near the device must be to a way, degrees: between two of them lies a gap of 20 where nothing changes. */
const NEAR = 35;
/** For how long without a break, ms. */
export const STAND_MS = 350;
/** The time a reading is smoothed over, ms. */
const SMOOTH_MS = 120;
/** Readings further apart than this don't follow on each other, ms. */
export const GAP_MS = 200;
/** How long after the last finger has left the glass it may be taken for another way, ms. */
export const QUIET_MS = 500;

/** The way the glass is held; null where it says none. */
export function wayOf({ x, y, z }: Down): Way | null {
  if (Math.hypot(x, y) < FLAT || z > OVER) return null;
  const lean = (Math.atan2(-x, -y) * 180) / Math.PI;
  return ([0, 90, -90] as const).find((way) => Math.abs(lean - way) < NEAR) ?? null;
}

/** The hold after a reading `down` at `at`, ms, on a glass a finger was last on at `touched` (now, while one is). */
export function turnStep(was: Hold, down: Down, at: number, touched: number): Hold {
  const gap = was.down === null || at - was.read > GAP_MS;
  const near = (to: number, from: number) => from + (1 - Math.exp(-(at - was.read) / SMOOTH_MS)) * (to - from);
  const smooth =
    was.down === null || gap
      ? down
      : { x: near(down.x, was.down.x), y: near(down.y, was.down.y), z: near(down.z, was.down.z) };
  const way = wayOf(smooth);
  const quiet = at - touched >= QUIET_MS;
  const now = { way: was.way, side: was.side, down: smooth, read: at, other: null, fresh: was.fresh && !quiet };
  if (way === null || way === was.way) return now;
  const since = !gap && was.other?.way === way ? was.other.since : at;
  if (quiet && (was.fresh || at - since >= STAND_MS)) return { ...now, way, side: way === 0 ? was.side : way };
  return { ...now, other: { way, since } };
}
