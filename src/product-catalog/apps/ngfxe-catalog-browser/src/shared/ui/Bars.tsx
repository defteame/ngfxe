// SPDX-License-Identifier: MPL-2.0
// Counts as graphite bars (they measure, they do not name), each row a link to the list filtered to what it counts.

import type { ReactNode } from "react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import { Link } from "./Link.tsx";

export interface Bar {
  label: string;
  /** A quieter word after the label (a letter's meaning, an id's name). */
  hint?: string;
  value: number;
  href: string;
}

/** Counts as horizontal bars, in the order given, against the largest; `wide` gives the labels more room. */
export function Bars({ bars, wide = false }: { bars: readonly Bar[]; wide?: boolean }): ReactNode {
  const max = Math.max(1, ...bars.map((b) => b.value));
  // a bar's track is its row less the room of the longest count and the gap before it, so its length is in proportion
  const room = `${max.toLocaleString("en").length}ch + 0.5rem`;
  return (
    // the rows' words line up with the section's label; their fill reaches a step beyond them
    <ul className="-mx-2 flex flex-col">
      {bars.map((bar) => (
        <li key={bar.label}>
          <Link
            to={bar.href}
            className={cn(
              interactive({ focus: "inside", fill: "quiet", icon: "none" }),
              "group/bar grid min-h-target items-center gap-3 rounded-sm px-2 text-body",
              wide ? "grid-cols-[minmax(0,15rem)_minmax(0,1fr)]" : "grid-cols-[minmax(0,9rem)_minmax(0,1fr)]",
            )}
          >
            <span className="flex min-w-0 items-baseline gap-1.5">
              <span className="truncate" title={bar.label}>
                {bar.label}
              </span>
              {bar.hint !== undefined ? (
                <span className="truncate text-note text-muted-foreground" title={bar.hint}>
                  {bar.hint}
                </span>
              ) : null}
            </span>
            <span className="flex min-w-0 items-center gap-2">
              <span
                data-bar={bar.value}
                style={{ width: `calc((100% - ${room}) * ${bar.value / max})` }}
                className={cn(
                  "h-3 min-w-px shrink-0 rounded-r-sm bg-muted-foreground transition-colors duration-(--dur-fast) group-hover/bar:bg-foreground",
                  bar.value === 0 && "bg-transparent",
                )}
              />
              <span className="shrink-0 text-note text-muted-foreground tabular-nums group-hover/bar:text-foreground">
                {bar.value.toLocaleString("en")}
              </span>
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}
