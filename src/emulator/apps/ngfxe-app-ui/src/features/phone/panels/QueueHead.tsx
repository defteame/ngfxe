// SPDX-License-Identifier: MPL-2.0
// The heading over a group of rows in the card beside the phone (`InstallPanel.tsx`): what they are, how many, and the
// one button for them all. It stays in sight at the list's top while its rows go by under it.

import type { ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

export function QueueHead({
  words,
  count,
  button,
  open = false,
}: {
  words: string;
  count: number;
  button?: ReactNode;
  /** One of its rows is open: a phone's window has the room for that row alone. */
  open?: boolean;
}) {
  return (
    <div
      // on a phone's window it takes less room than its button, which is as tall as a finger needs and has no edges
      className={cn(
        "sticky top-0 z-(--z-raised) flex h-control-sm shrink-0 items-center gap-1.5 bg-popover phone:-mb-1",
        open && "phone:static",
      )}
      data-queue-head=""
    >
      <h3 className="min-w-0 truncate text-body font-medium">{words}</h3>
      <span className="mr-auto text-note text-muted-foreground tabular-nums">{count}</span>
      {button}
    </div>
  );
}
