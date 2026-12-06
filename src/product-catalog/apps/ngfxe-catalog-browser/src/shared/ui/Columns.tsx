// SPDX-License-Identifier: MPL-2.0
// Counts as graphite columns over an ordered axis (the years), each a link to what it counts, at least a target wide:
// on a narrow page the row scrolls across, its edges fading.

import type { ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Bar } from "./Bars.tsx";
import { Link } from "./Link.tsx";

/** Counts as columns, in the order given, against the largest; `height`, the tallest column's, CSS pixels. */
export function Columns({ columns, height = 132 }: { columns: readonly Bar[]; height?: number }): ReactNode {
  const max = Math.max(1, ...columns.map((c) => c.value));
  return (
    <div className="flex scroll-fade-x items-end gap-0.5 overflow-x-auto overscroll-x-contain pb-1">
      {columns.map((c) => (
        <Link
          key={c.label}
          to={c.href}
          className={cn(
            interactive({ focus: "inside", fill: "quiet", icon: "none" }),
            "group/col flex min-w-target flex-1 flex-col items-center gap-1 rounded-sm py-1",
          )}
        >
          <span className="text-note text-muted-foreground tabular-nums group-hover/col:text-foreground">
            {c.value}
          </span>
          <span style={{ height }} className="flex w-full items-end justify-center">
            <span
              style={{ height: `${(100 * c.value) / max}%` }}
              className="w-full max-w-6 min-w-2 rounded-t-sm bg-muted-foreground transition-colors duration-(--dur-fast) group-hover/col:bg-foreground"
            />
          </span>
          <span className="text-note text-muted-foreground tabular-nums group-hover/col:text-foreground">
            {c.label}
          </span>
        </Link>
      ))}
    </div>
  );
}
