// SPDX-License-Identifier: MPL-2.0
// How the person holds the device, as the page knows it (`../../../store/ui.ts`'s `PageTurn`), told to the kit's frame,
// and the side the device's sensor has it on, kept: the next phone, and the next visit, begin on it.

import { useEffect, useLayoutEffect } from "react";

import { askFrame, heldLies, layOn, onFrame, sideNow } from "@ngfxe/ui-kit/frame";
import { useApp, useAppStore } from "../../../store/context";

export function usePageTurn(): void {
  const store = useAppStore();
  const { side, sensor, times } = useApp((s) => s.pageTurn);
  useLayoutEffect(() => {
    layOn(side);
    askFrame({ follow: sensor !== false, turned: times > 0 });
  }, [side, sensor, times]);
  useEffect(
    () =>
      onFrame(() => {
        if (heldLies() && sideNow() !== store.getState().pageTurn.side)
          store.getState().setPageTurn({ side: sideNow() });
      }),
    [store],
  );
}
