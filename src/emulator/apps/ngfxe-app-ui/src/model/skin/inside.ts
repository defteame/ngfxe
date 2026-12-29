// SPDX-License-Identifier: MPL-2.0
// Whether a phone that opens has its keyboard inside: one that the position it stands in does not reach, by its face's
// positions alone (`Face.poses`).

import { keyboardOn } from "@ngfxe/core";

import type { Face } from "../../core/types";
import { MOVE_KEY, shownPose } from "./views";

/** Whether the phone stands closed over a keyboard: its letters are typed once it is open. */
export function keyboardInside(phone: {
  face: Pick<Face, "names" | "poses" | "typing">;
  pose?: number | undefined;
}): boolean {
  const { face } = phone;
  return keyboardOn(face, shownPose(phone)) === null && face.poses.some((_, p) => keyboardOn(face, p) !== null);
}

/** What is said of a letter typed then. */
export const OPEN_TO_TYPE = `Open the lid to type (${MOVE_KEY})`;
