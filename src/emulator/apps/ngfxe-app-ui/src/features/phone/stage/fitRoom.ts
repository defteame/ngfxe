// SPDX-License-Identifier: MPL-2.0
// The room that "as large as fits" reads for a phone in a pose: the stage's, less what the phone keeps from its edges.
// And the fit between two crisp scales of a phone that has crisp ones elsewhere (`betweenSteps`).

import { CLOSE, PILL_ROOM, type Takes } from "../../../model/skin/edgePills";
import { betweenFit, type Box, type FitRoom, type PosesFit, type PoseAt } from "../../../model/skin/scene";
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
