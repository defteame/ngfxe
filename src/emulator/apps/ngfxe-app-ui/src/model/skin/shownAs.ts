// SPDX-License-Identifier: MPL-2.0
// How a phone is shown: whole, or a phone held sideways before a wide display as that display large, its keys laid out
// again round it (`./closeUp.ts`). What a person sees is chosen for a phone in each of its positions, on a phone's
// screen for each way of holding that; how the page lies under it on a screen that stands is a choice of its own, for
// the phone in all of its positions. The View menus have both in one list of ways
// (`waysOf`), the same in every window and every position.

import type { Face } from "../../core/types";
import { arrangementOn, closeUpFacts, opensWide, type Arrangement, type KeysAt } from "./closeUp";
import { moveFirst, shownPose } from "./views";

export type ShownAs = "whole" | "large";

/** Their names. */
export const SHOWN_AS: Readonly<Record<ShownAs, string>> = {
  whole: "Whole phone",
  large: "Screen and keys",
};

/** Where a phone without a keyboard has its keys then, as the key that puts them there is called. */
export const KEYS_AT: Readonly<Record<KeysAt, string>> = {
  beside: "Keys beside screen",
  below: "Keys below screen",
};

/** Whether a phone has more ways than one to be shown, in any of its positions: its View menus list them in all. */
export const hasWays = (face: Face): boolean => opensWide(face);

/** Whether its large display has a keyboard laid out under it, not a few keys alone. */
export const keyboardUnder = (face: Face): boolean =>
  face.poses.some((_, pose) => (closeUpFacts(face, pose)?.cells.length ?? 0) > 0);

/** A way in the View menus: one of `ShownAs`, or the large display across the top of a page that stands. */
export type Way = ShownAs | "upright";
export const WAYS: Readonly<Record<Way, string>> = { ...SHOWN_AS, upright: "Upright" };

/** What only a page that stands in the window can have says in one that lies. */
export const STANDS_ONLY = "Upright window only";

/** A way as it is listed: the one in force (`on`), and why it can't be had now (`waits`). */
export interface WayNow {
  readonly id: Way;
  readonly on: boolean;
  readonly waits: string | null;
}

/** A phone's ways in their one order, whatever the window and the position are: *Screen and keys*, *Whole phone*, and on
 *  a phone's window *Upright*. Empty for a phone with one way. What a position or the window forbids stays in its place
 *  and says why. */
export function waysOf(
  phone: { readonly face: Face; readonly pose?: number | undefined },
  {
    shown,
    upright,
    window,
  }: {
    /** How it is shown now; null: in the one way of its position. */
    readonly shown: ShownAs | null;
    /** The person keeps the page upright under it. */
    readonly upright: boolean;
    /** A phone's window, by how it lies; null: another. */
    readonly window: "stands" | "lies" | null;
  },
): readonly WayNow[] {
  if (!hasWays(phone.face)) return [];
  const lid = closeUpFacts(phone.face, shownPose(phone)) === null ? moveFirst(phone) : null;
  const large = lid === null && isLarge(shown);
  const across = large && upright && window === "stands";
  const list: WayNow[] = [{ id: "large", on: large && !across, waits: lid }];
  list.push({ id: "whole", on: !large, waits: null });
  if (window !== null) list.push({ id: "upright", on: across, waits: lid ?? (window === "lies" ? STANDS_ONLY : null) });
  return list;
}

/** Whether the display is large, the keys laid out again round it; null: a phone shown the one way it has. */
export const isLarge = (shown: ShownAs | null): boolean => shown === "large";

/** How the page lies on a phone's window, whoever turned it there; null: on another window. */
export type PageLies = "upright" | "sideways" | null;

/** The way a phone before a wide display is shown until a person chooses: whole, but on a phone's window its display
 *  large, its keys at a finger's size, where the device is held on its side as that phone is, and upright too for one
 *  that was opened for its display. */
export const firstShown = (face: Face, page: PageLies): ShownAs =>
  page === "sideways" || (page === "upright" && face.poses.length > 1) ? "large" : "whole";

/** What a choice of the way is kept under, for the phone in a position (`pose`: its id): apart for a page on its side,
 *  so a choice made there leaves the upright one as it was. */
export const keptUnder = (pose: string, page: PageLies): string => (page === "sideways" ? `${pose}/sideways` : pose);

/** What a stage lays out for it: on one that stands, as a page kept upright does, the display goes across the top. */
export function arrangementOf(shown: ShownAs, stage: { readonly w: number; readonly h: number }): Arrangement {
  return shown === "whole" ? "whole" : arrangementOn(stage);
}
