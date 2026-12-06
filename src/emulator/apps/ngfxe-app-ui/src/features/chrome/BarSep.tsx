// SPDX-License-Identifier: MPL-2.0
// A quiet rule between a bar's groups (meter groups, the status bar and what joins its end): one height and one room on
// either side (`edge`: at the start of what joins the bar's end, whose room before it is the bar's end padding).

import { cn } from "@ngfxe/ui-kit/utils";

export function BarSep({ edge = false }: { edge?: boolean }) {
  return (
    <span className={cn("h-4 w-px shrink-0 bg-border", edge ? "mr-0.5" : "mx-0.5")} aria-hidden="true" data-sep="" />
  );
}
