// SPDX-License-Identifier: MPL-2.0
// An action tile: an action and its state in two lines at the card token's height (its icon, its name, a note with its
// state, a lamp while on); a grid of them is the running phone's quick actions. `aria-pressed` for a toggle. Its focus
// ring is inside, as a row's: the grid is in a scrolling panel whose edge may stop flush with a tile, cutting a ring
// drawn outside.

import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { cardButton } from "./card";
import { interactive } from "./interactive";

function Tile({
  icon,
  title,
  note,
  on,
  className,
  ...props
}: Omit<ComponentProps<"button">, "title"> & { icon?: ReactNode; title: ReactNode; note?: ReactNode; on?: boolean }) {
  return (
    <button
      type="button"
      data-slot="tile"
      // its words whole in a tooltip, where they are cut
      title={typeof title === "string" ? (typeof note === "string" ? `${title}\n${note}` : title) : undefined}
      aria-pressed={on}
      className={cn(
        interactive({ focus: "inside" }),
        cardButton,
        "relative flex min-h-card w-full min-w-0 items-center gap-3 px-row-x text-left aria-pressed:border-selected-border aria-pressed:bg-selected-card aria-pressed:not-disabled:hover:border-selected-border",
        className,
      )}
      {...props}
    >
      {icon ? <span className="flex text-muted-foreground">{icon}</span> : null}
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-body font-strong text-foreground">{title}</span>
        {note ? (
          <span data-slot="tile-note" className="truncate text-note text-muted-foreground">
            {note}
          </span>
        ) : null}
      </span>
      {on === undefined ? null : (
        <span
          aria-hidden="true"
          className={cn("size-2 shrink-0 rounded-full", on ? "bg-primary" : "border border-faint-foreground")}
        />
      )}
    </button>
  );
}

export { Tile };
