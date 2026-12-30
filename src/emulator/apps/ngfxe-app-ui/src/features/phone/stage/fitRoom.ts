// SPDX-License-Identifier: MPL-2.0
// The room that "as large as fits" reads for a phone in a pose: the stage's, less what the phone keeps from its edges.
// The fit between two crisp scales of a phone that has crisp ones elsewhere (`betweenSteps`). And the end of the stage
// that a phone leaves free for the hidden bars' arrow where it is larger so (`largerBeside`).

import { CLOSE, CLOSE_GAIN, PILL_ROOM, type Takes } from "../../../model/skin/edgePills";
import {
  betweenFit,
  posesFit,
  shifted,
  type Box,
  type FitRoom,
  type PosesFit,
  type PoseAt,
  type Scene,
} from "../../../model/skin/scene";
import { STEP_GAIN } from "../../../model/skin/size";
import { betweenClear, keepAtLeast, LEAST_CLEAR, type Edges } from "../../../shared/layout/occluders";
import type { Room } from "../../../shared/layout/room";

export interface Keeps {
  /** What the drawn phone keeps from the bars and the menu beside the stage. */
  readonly beside: Edges;
  readonly drawn: boolean;
  /** Held sideways in this pose, its display across the stage. */
  readonly sideways: boolean;
  /** Each pose of the phone has a size of its own. */
  readonly alone: boolean;
  /** How it takes the stage; one that takes all of it counts its buttons by itself. */
  readonly takes: Takes;
  /** The ways that the buttons beside its case stand in (`pillWays`). */
  readonly across: boolean;
  readonly down: boolean;
}

export function fitRoomOf(room: Room, k: Keeps): FitRoom {
  if (k.takes !== "crisp") {
    // a case that runs over the stage's edges: what has to stand in it has what it keeps from them (`Scene.kept`)
    return { ...room, keep: k.takes === "over" ? k.beside : keepAtLeast(k.beside, CLOSE) };
  }
  if (!k.sideways && !k.alone) return k.drawn ? { ...room, keep: k.beside } : room;
  const keep = keepAtLeast(k.beside, k.sideways ? LEAST_CLEAR : betweenClear(room.height));
  const ends = keepAtLeast(keep, PILL_ROOM);
  return {
    ...room,
    keep: {
      ...keep,
      ...(k.across ? { left: ends.left, right: ends.right } : {}),
      ...(k.down ? { top: ends.top, bottom: ends.bottom } : {}),
    },
  };
}

const NONE: Edges = { top: 0, right: 0, bottom: 0, left: 0 };

/** The size between two crisp ones of a phone that stands at a crisp one elsewhere (`fitsBetween`), on a phone's screen:
 *  where that (`crisp`) leaves more than a quarter of the stage empty, as large as it fits clear of the edges in all of
 *  its `poses`. Null where the crisp one stays: also below the least scale, where it fills the stage. */
export function betweenSteps(
  room: FitRoom,
  poses: readonly PoseAt[],
  crisp: PosesFit,
  clear: readonly (readonly Box[])[],
): PosesFit | null {
  if (crisp.dpr > room.dpr) return null;
  const keep = keepAtLeast(room.keep ?? NONE, betweenClear(room.height));
  return betweenFit({ ...room, keep }, poses, crisp, clear, STEP_GAIN);
}

/** What a phone leaves free at the ends of its stage, CSS pixels. */
export interface Ends {
  readonly left: number;
  readonly right: number;
}

export const NO_ENDS: Ends = { left: 0, right: 0 };

/** The room between them. */
export const betweenEnds = (room: Room, ends: Ends): Room =>
  ends === NO_ENDS ? room : { ...room, width: Math.max(0, room.width - ends.left - ends.right) };

/** A scene laid out for that room, in the stage's middle with them: the phone stands between them. */
export function withEnds(scene: Scene, { left, right }: Ends): Scene {
  if (left === 0 && right === 0) return scene;
  return {
    ...scene,
    w: scene.w + left + right,
    items: scene.items.map((item) => shifted(item, left, 0)),
    ...(scene.kept && { kept: { ...scene.kept, x: scene.kept.x + left } }),
  };
}

/** The end of the stage at which the hidden bars' arrow stands (`clear`, `floatingSets`), as wide as the arrow in whole
 *  device pixels, of which half are the phone's way off the middle. Null where nothing stands at an end. */
function endOf(room: Room, clear: readonly (readonly Box[])[]): Ends | null {
  const box = clear[0]?.[0];
  if (box === undefined || box.w <= 0) return null;
  const free = (2 * Math.ceil((box.w * room.dpr) / 2 - 1e-6)) / room.dpr;
  if (box.x + box.w > room.width - 1) return { left: 0, right: free };
  return box.x < 1 ? { left: free, right: 0 } : null;
}

/** What a phone whose case runs over the stage's edges leaves free at the ends of it: the arrow's end where it is
 *  larger so than in the stage's middle, where a key or a sign that would lie under the arrow makes it smaller. The
 *  shown bar takes more of that end, so with the bar hidden no phone is smaller than beside it. */
export function largerBeside(room: FitRoom, clear: readonly (readonly Box[])[], at: (ends: Ends) => PoseAt): Ends {
  const end = endOf(room, clear);
  if (end === null) return NO_ENDS;
  const size = (ends: Ends) => {
    const poses = [at(ends)];
    const crisp = posesFit(room, poses, clear);
    const fit = betweenFit(room, poses, crisp, clear, CLOSE_GAIN) ?? crisp;
    return fit.scale / fit.dpr;
  };
  return size(end) > size(NO_ENDS) * 1.001 ? end : NO_ENDS;
}
