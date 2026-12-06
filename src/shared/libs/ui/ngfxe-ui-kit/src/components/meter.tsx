// SPDX-License-Identifier: MPL-2.0
// A meter: one fact of a running phone in a status line (an icon and a figure: the speed, the signal, the clock, the
// DSP), in a desktop's status bar and a phone's status line alike. A meter that opens its section is a button. A step
// under the small control's height, the note's words; at least a target wide, its hit area a target's height
// (`--spacing-target`). Under the pointer the hover's step; its words to the words' colour, a warning's kept.

import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

function Meter({
  icon,
  children,
  tone,
  className,
  ...props
}: ComponentProps<"button"> & { icon?: ReactNode; tone?: "warn" | "dim" }) {
  return (
    <button
      type="button"
      data-slot="meter"
      className={cn(
        interactive({ focus: "inside", fill: "quiet", dim: false, icon: "xs" }),
        "relative inline-flex h-[calc(var(--spacing-control-sm)-0.25rem)] min-w-target shrink-0 items-center justify-center gap-1.5 rounded-md px-1.5 text-note whitespace-nowrap text-muted-foreground tabular-nums transition-colors duration-(--dur-fast) after:absolute after:inset-x-0 after:-inset-y-[calc((var(--spacing-target)-var(--spacing-control-sm)+0.25rem)/2)] after:content-['']",
        // under the pointer the secondary words step to the words; a warning keeps its colour, the fill's step alone
        tone === "warn" ? "text-warning" : "not-disabled:hover:text-foreground",
        tone === "dim" && "text-muted-foreground",
        className,
      )}
      {...props}
    >
      {icon}
      {children}
    </button>
  );
}

export { Meter };
