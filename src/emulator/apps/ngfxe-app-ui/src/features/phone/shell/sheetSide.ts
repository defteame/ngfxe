// SPDX-License-Identifier: MPL-2.0
// Where the phone's two sheets stand (`./MenuSheet.tsx`, `./ViewSheet.tsx`): at the window's foot, or on a page on its
// side as a panel at the device's foot, over the bar that lies there (`../../../shared/layout/rail.ts`).

import { useState, useSyncExternalStore } from "react";

import { onOverlays, openOverlays } from "@ngfxe/ui-kit/overlay";
import type { SheetSide } from "@ngfxe/ui-kit/patterns/bottom-sheet";
import { useRail } from "../../../shared/layout/rail";

/** The side of the sheet that `own` finds, `open` or not. It is drawn anew at another only while nothing stands over
 *  it, and as soon as that is gone: a form opened from it brings the device's keyboard, for which a page held sideways
 *  stands up, and the sheet drawn after the form would lie over it. */
export function useSideOfSheet(own: string, open: boolean): SheetSide {
  const now: SheetSide = useRail() ?? "bottom";
  const [side, setSide] = useState(now);
  const under = useSyncExternalStore(onOverlays, () => openOverlays().some((o) => o.el.closest(own) === null));
  if (side !== now && !(open && under)) setSide(now);
  return side;
}
