// SPDX-License-Identifier: MPL-2.0
// How many notices wait (the immersive view's, the kit's `useHeldNotices`): a small count on what opens the menu.

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { cn } from "@ngfxe/ui-kit/utils";

/** The count (`n`, up to nine shown), placed by `className` (absolute where it rides on a control). */
export function HeldBadge({ n, className }: { n: number; className?: string }) {
  return (
    <Badge
      variant="solid"
      size="count"
      aria-hidden="true"
      data-held-notices={n}
      className={cn("pointer-events-none absolute", className)}
    >
      {n > 9 ? "9+" : n}
    </Badge>
  );
}
