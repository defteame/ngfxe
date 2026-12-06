// SPDX-License-Identifier: MPL-2.0
// A meter's words in a slot as wide as the widest it ever shows, so nothing moves as its value changes.

import { type ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

/** A value in a slot as wide as `widest` (laid unseen in the same cell), so the bar keeps its width whatever is shown.
 */
export function MeterSlot({
  widest,
  className,
  children,
}: {
  widest: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span className="grid justify-items-start text-left font-medium tabular-nums" data-slot-of={widest}>
      <span className="invisible col-start-1 row-start-1" aria-hidden="true">
        {widest}
      </span>
      <span className={cn("col-start-1 row-start-1", className)}>{children}</span>
    </span>
  );
}
