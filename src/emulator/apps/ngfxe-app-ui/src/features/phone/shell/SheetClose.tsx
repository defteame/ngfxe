// SPDX-License-Identifier: MPL-2.0
// The close of a sheet that stands at a side of the page, in place of the handle it has at the foot: a handle says
// nothing of a drag to the side.

import { XIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useSheetSide } from "@ngfxe/ui-kit/patterns/bottom-sheet";

/** At the end of a sheet's head: its last sign as far from the right as the name is from the left (the head already pulls
 *  its actions by two steps: the rest of a control's inset, never nearer the edge than half a step). */
export const HEAD_END =
  "-mr-[min(calc((var(--spacing-target)-var(--spacing-icon-xs))/2-var(--spacing)*2),calc(var(--spacing-pad)-var(--spacing)*2.5))] flex items-center gap-1";

export function SheetClose({ onClose }: { onClose: () => void }) {
  return useSheetSide() === "bottom" ? null : (
    <Button variant="ghost" size="icon-bar" aria-label="Close" data-sheet-close="" onClick={onClose}>
      <XIcon />
    </Button>
  );
}
