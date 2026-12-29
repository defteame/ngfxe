// SPDX-License-Identifier: MPL-2.0
// When the lid of a phone that opens stands out in the bar (`../registry/stage.tsx`'s `told`): on a closed
// phone, until the person has opened one in this browser, by whatever way and on whatever phone, as a closed one does not
// show that it opens; and while a letter typed on a closed phone waits for the keyboard inside it.

import { OPEN_TO_TYPE } from "../../../model/skin/inside";
import { nextMove, OPEN } from "../../../model/skin/views";
import type { AppState } from "../../../store/store";

export function lidTold(s: Pick<AppState, "phone" | "used" | "notice">): boolean {
  const move = s.phone === null ? null : nextMove(s.phone);
  if (move?.id !== OPEN) return false;
  return s.used.opened !== true || s.notice?.text === OPEN_TO_TYPE;
}
