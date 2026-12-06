// SPDX-License-Identifier: MPL-2.0
// Stop's icon: a small filled square, a player's stop, for every Stop (never the outline square, which reads as a
// checkbox). Drawn at three quarters of its icon box, since a full-size filled square reads heavier than the words
// beside it, in their colour.

import { SquareIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../utils";

function StopIcon({ className, ...props }: ComponentProps<typeof SquareIcon>) {
  return (
    <SquareIcon
      data-slot="stop-icon"
      aria-hidden="true"
      className={cn("scale-75 fill-current", className)}
      {...props}
    />
  );
}

export { StopIcon };
