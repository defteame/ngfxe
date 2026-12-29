// SPDX-License-Identifier: MPL-2.0
// The room that "as large as fits" reads for a phone in a pose: the stage's, less what the phone keeps from its edges.

import { CLOSE, PILL_ROOM, type Takes } from "../../../model/skin/edgePills";
import type { FitRoom } from "../../../model/skin/scene";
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
