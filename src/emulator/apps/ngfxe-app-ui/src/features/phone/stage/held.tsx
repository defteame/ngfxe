// SPDX-License-Identifier: MPL-2.0
// The phone in its room of the page. One that is held on its side lies a quarter turned there while the page stands
// (`@ngfxe/ui-kit/frame`'s `useLaid`), so it alone is drawn in one box that is turned: its room has its sides swapped,
// and everything in the box is laid out and measured as if nothing were turned (`laidBoxOf`, `laidPointOf`). What the
// page itself puts on the stage is not in it.

import type { CSSProperties, ReactNode } from "react";

import { laidStyle, turnedBox, type Turn } from "@ngfxe/ui-kit/frame";

import type { Box } from "../../../model/skin/scene";

interface Size {
  readonly width: number;
  readonly height: number;
}

/** A room of the page's, or edges kept in it, as the phone that lies so has it. */
export const heldRoom = <R extends Size>(turn: Turn, room: R): R =>
  turn === 0 ? room : { ...room, width: room.height, height: room.width };

/** A box in a room of the page's in the directions of the phone that lies so in it. */
export function heldBox(turn: Turn, room: Size, b: Box): Box {
  if (turn === 0) return b;
  const at = turnedBox(
    { left: b.x, right: b.x + b.w, top: b.y, bottom: b.y + b.h },
    { turn, width: room.width, height: room.height },
  );
  return { x: at.x, y: at.y, w: at.width, h: at.height };
}

/** Which way in the box is down in the page, for what falls there (`--down-x`, `--down-y`). */
const downOf = (turn: Turn): CSSProperties & Record<"--down-x" | "--down-y", number> => ({
  "--down-x": Math.sign(turn),
  "--down-y": turn === 0 ? 1 : 0,
});

/** The box, filling a positioned one of the page's of the size `room`. */
export function HeldBox({ turn, room, children }: { turn: Turn; room: Size; children: ReactNode }) {
  return (
    <div
      className="absolute"
      style={{ ...laidStyle(turn, room), ...downOf(turn) }}
      data-laid={turn === 0 ? undefined : turn === 90 ? "right" : "left"}
    >
      {children}
    </div>
  );
}
