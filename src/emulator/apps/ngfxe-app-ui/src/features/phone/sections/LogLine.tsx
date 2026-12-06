// SPDX-License-Identifier: MPL-2.0
// One line of the Logs section: the first line of its kind as printed and, when more came, how many (a small muted
// badge) with the latest's time; a group of near-identical lines (`../../../model/log/lines.ts`) says how many more are
// like it, with a disclosure listing their values and counts. Drawn again only when its entry moved (`rev`).

import { memo } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { cn } from "@ngfxe/ui-kit/utils";
import { type LogEntry, varies } from "../../../model/log/book";
import { countText, moreText, timeText, timesText } from "../../../model/log/words";

export const LogLine = memo(function LogLine({
  entry: e,
  open,
  onToggle,
}: {
  entry: LogEntry;
  /** Its entry's changes: the row is drawn again when they move (the book changes the entry in place). */
  rev: number;
  open: boolean;
  onToggle: (id: number) => void;
}) {
  const group = varies(e);
  return (
    <div
      className={cn("break-words whitespace-pre-wrap", e.dev && "text-muted-foreground")}
      data-log-line=""
      data-dev={e.dev ? "" : undefined}
    >
      {e.text}
      {e.count > 1 && !group ? (
        <Badge variant="outline" className="ml-2 align-baseline tabular-nums" data-log-count="">
          {timesText(e.count)}
        </Badge>
      ) : null}
      {group ? (
        <button
          type="button"
          className="ml-2 font-sans text-muted-foreground underline decoration-dotted underline-offset-2 hover:text-foreground"
          aria-expanded={open}
          data-log-more=""
          onClick={() => {
            onToggle(e.id);
          }}
        >
          {moreText(e.count - 1)}
        </button>
      ) : null}
      {e.count > 1 ? (
        <span className="ml-2 font-sans text-muted-foreground tabular-nums">{timeText(e.last)}</span>
      ) : null}
      {group && open && e.values ? (
        <ul className="mt-1 mb-1.5 flex flex-wrap gap-x-3 gap-y-0.5 pl-4 text-muted-foreground" data-log-values="">
          {[...e.values].map(([v, n]) => (
            <li key={v} className="tabular-nums">
              {v} <span className="font-sans">{timesText(n)}</span>
            </li>
          ))}
          {e.otherValues > 0 ? <li className="font-sans">+{countText(e.otherValues)} others</li> : null}
        </ul>
      ) : null}
    </div>
  );
});
