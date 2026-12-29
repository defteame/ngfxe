// SPDX-License-Identifier: MPL-2.0
// A person takes the phone to its next position, at a button of the bar (`./PoseSwitch.tsx`) or at the lid's edge
// (`../stage/LidEdge.tsx`).

import { askGravity, gravityAsks } from "@ngfxe/ui-kit/gravity";

import { OPEN } from "../../../model/skin/views";
import type { AppStore } from "../../../store/store";

export function takeMove(store: AppStore, { to, id }: { to: number; id: string }): void {
  const take = () => {
    store.getState().setPose(to);
  };
  // where the page follows the phone's sensor the browser asks for it once a visit, and only at a tap: this one, as the
  // page lies down with the phone it opens
  if (id === OPEN && store.getState().pageTurn.sensor === true && gravityAsks()) void askGravity().finally(take);
  else take();
}
