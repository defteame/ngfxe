// SPDX-License-Identifier: MPL-2.0
// The room that "as large as fits" reads for a phone in a pose: the stage's, less what the phone keeps from its edges.

import { CLOSE, OVER, PILL_ROOM, type Takes } from "../../../model/skin/edgePills";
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
    // what has to stand in it where its case runs over: a pixel less for the roundings
    return { ...room, keep: keepAtLeast(k.beside, k.takes === "over" ? OVER - 1 : CLOSE) };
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
