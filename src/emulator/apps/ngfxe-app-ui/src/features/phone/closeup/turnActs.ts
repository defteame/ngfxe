// SPDX-License-Identifier: MPL-2.0
// What a person says of how they hold the device with a phone on its side in it (`./usePageTurn.ts`), the same from the
// page's note about it (`./TurnHint.tsx`), the View menu and the palette (`../registry/commands.ts`).

import { askGravity } from "@ngfxe/ui-kit/gravity";
import type { UiSlice } from "../../../store/ui";

type Turned = Pick<UiSlice, "setPageTurn" | "pageTurn">;

/** Turns the page round and keeps it there, the sensor without a say: on the side the phone lies on, then on the other
 *  one, then upright again, the phone as it lay at first. */
export function turnRound(s: Turned): void {
  const { times, side } = s.pageTurn;
  if (times === 0) s.setPageTurn({ times: 1, sensor: false });
  else s.setPageTurn({ times: times === 1 ? 2 : 0, side: side === 90 ? -90 : 90, sensor: false });
}

/** Has the page follow how the device is held, asked from a tap where the system asks first; without its word the page
 *  stays as it lies. */
export function followPhone(s: Turned): void {
  void askGravity().then((given) => {
    s.setPageTurn({ sensor: given, ...(given ? { times: 0 } : {}) });
  });
}
