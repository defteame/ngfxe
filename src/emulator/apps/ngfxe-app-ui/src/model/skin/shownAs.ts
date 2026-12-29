// SPDX-License-Identifier: MPL-2.0
// How a phone is shown: whole, or a phone held sideways before a wide display as that display large, its keys laid out
// again round it or in a picture of its own keyboard (`./closeUp.ts`). What a person sees is chosen for a phone in each
// of its positions; how the page lies under it is a choice of its own, for the phone in all of them. The View menus have
// both in one list of ways (`waysOf`), the same in every window and every position.

import type { Face } from "../../core/types";
import { arrangementOn, closeUpFacts, opensWide, type Arrangement } from "./closeUp";
import { moveFirst, shownPose } from "./views";

export type ShownAs = "whole" | "large" | "keyboard";

/** Their names. */
export const SHOWN_AS: Readonly<Record<ShownAs, string>> = {
  whole: "Whole phone",
  large: "Screen and keys",
  keyboard: "Photo keyboard",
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

/** A phone's ways in their one order, whatever the window and the position are: *Screen and keys*, its keyboard's
 *  picture (`pictured`), *Whole phone*, and on a phone's window *Upright*. Empty for a phone with one way. What a
 *  position or the window forbids stays in its place and says why. */
export function waysOf(
  phone: { readonly face: Face; readonly pose?: number | undefined },
  {
    shown,
    upright,
    pictured,
    window,
  }: {
    /** How it is shown now (`waysShown`); null: in the one way of its position. */
    readonly shown: ShownAs | null;
    /** The person keeps the page upright under it. */
    readonly upright: boolean;
    readonly pictured: boolean;
    /** A phone's window, by how it lies; null: another. */
    readonly window: "stands" | "lies" | null;
  },
): readonly WayNow[] {
  if (!hasWays(phone.face)) return [];
  const lid = closeUpFacts(phone.face, shownPose(phone)) === null ? moveFirst(phone) : null;
  const large = lid === null && isLarge(shown);
  const across = large && upright && window === "stands";
  const list: WayNow[] = [{ id: "large", on: shown === "large" && large && !across, waits: lid }];
  if (pictured && window !== null)
    list.push({ id: "keyboard", on: shown === "keyboard" && large && !across, waits: lid });
  list.push({ id: "whole", on: !large, waits: null });
  if (window !== null) list.push({ id: "upright", on: across, waits: lid ?? (window === "lies" ? STANDS_ONLY : null) });
  return list;
}

/** Whether the display is large, the keys laid out again round it; null: a phone shown the one way it has. */
export const isLarge = (shown: ShownAs | null): boolean => shown !== null && shown !== "whole";

/** The ways a phone may be shown in a position, its keyboard `pictured` or not; null where whole is the only one, so
 *  that nothing is there to choose. */
export function waysShown(face: Face, pose: number, pictured: boolean): readonly ShownAs[] | null {
  if (closeUpFacts(face, pose) === null) return null;
  return pictured ? ["whole", "large", "keyboard"] : ["whole", "large"];
}

/** The way it is shown until a person chooses: whole, but on a phone's window (`own`) one that was opened there for its
 *  display large, its keys at a finger's size, whatever the window's height. */
export const firstShown = (face: Face, own: boolean): ShownAs => (own && face.poses.length > 1 ? "large" : "whole");

/** The way a phone is shown of those it `has`: the person's own (`kept`), else the `first` one; a keyboard whose picture
 *  is not there is drawn. */
export function shownOf(has: readonly ShownAs[], kept: ShownAs | undefined, first: ShownAs): ShownAs {
  const shown = kept ?? first;
  return has.includes(shown) ? shown : isLarge(shown) && has.includes("large") ? "large" : "whole";
}

/** What a stage lays out for it: on one that stands, as a page kept upright does, the display goes across the top. */
export function arrangementOf(shown: ShownAs, stage: { readonly w: number; readonly h: number }): Arrangement {
  return shown === "whole" ? "whole" : arrangementOn(shown === "keyboard" ? "photo" : "drawn", stage);
}
