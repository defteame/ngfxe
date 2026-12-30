// SPDX-License-Identifier: MPL-2.0
// A panel's or a sheet's head, the same on every device: an optional leading control (Back, the panel's toggle), its
// title with a state under or beside it (a dot and its word), its actions at the end (icon buttons, a ⋯ menu, fold or
// close), a hairline under it. `--panel-head` tall, as is the rail's block beside it, so one line runs under both.
// `size="sm"` is a sheet's quieter head: the body's size, a control's height, small controls.

import type { ReactNode } from "react";

import { cn } from "../utils";
import { StatusDot, type StatusTone } from "./status";

type Tone = StatusTone;

function PanelHeader({
  lead,
  title,
  state,
  tone = "quiet",
  actions,
  size = "default",
  className,
}: {
  lead?: ReactNode;
  title: ReactNode;
  state?: ReactNode;
  tone?: Tone;
  actions?: ReactNode;
  size?: "default" | "sm";
  className?: string;
}) {
  return (
    <div
      data-slot="panel-header"
      data-size={size}
      className={cn(
        "flex shrink-0 items-center gap-2 px-sheet hairline-b",
        size === "sm" ? "min-h-control py-1" : "min-h-panel-head py-1.5",
        className,
      )}
    >
      {lead ? <span className="-ml-2 flex shrink-0">{lead}</span> : null}
      <span className="flex min-w-0 flex-1 flex-col">
        <span
          title={typeof title === "string" ? title : undefined}
          className={cn(
            "truncate font-heading font-semibold tracking-tight text-foreground",
            size === "sm" ? "text-body" : "text-title",
          )}
        >
          {title}
        </span>
        {state ? (
          <span className="flex items-center gap-1.5 text-note text-muted-foreground">
            <StatusDot tone={tone} />
            {state}
          </span>
        ) : null}
      </span>
      {actions ? <span className="-mr-2 flex shrink-0 items-center gap-0.5">{actions}</span> : null}
    </div>
  );
}

export { PanelHeader };
