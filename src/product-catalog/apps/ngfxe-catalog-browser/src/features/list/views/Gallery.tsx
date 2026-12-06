// SPDX-License-Identifier: MPL-2.0
// The rows as a gallery of picture cards, in the table's order and groups. A line holds as many cards as come nearest
// the chosen size, sharing its room; only the lines in view are drawn.

import { ChevronRightIcon } from "lucide-react";
import { type ReactNode, useCallback, useMemo, useRef, useState } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Details } from "../../../model/details.ts";
import type { Catalogue } from "../../../model/fields.ts";
import { membersOf } from "../../../model/fold.ts";
import { linesOf } from "../../../model/lines.ts";
import type { Group } from "../../../model/list.ts";
import type { CellColumn, Row } from "../../../model/wire.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { useElementWidth, useTokenPx, useVirtual } from "../../../shared/lib/virtual.ts";
import { GalleryCard } from "./GalleryCard.tsx";
import { pictureHeight, useWordsHeight } from "./cards.ts";

/** The room between cards (`gap-3`), and a group heading's height. */
const GAP = 12;

export function Gallery({
  rows,
  groups,
  groupTitle,
  size,
  rowHref,
  compare,
  selecting,
  selected,
  details,
  catalogue,
  cells,
}: {
  rows: readonly Row[];
  groups: readonly Group[] | null;
  groupTitle: (group: Group) => string;
  /** A card's width as chosen; the line's room sets it near that. */
  size: number;
  rowHref: (row: Row) => string;
  compare: CompareSet | null;
  selecting: boolean;
  /** The product type open in the side panel. */
  selected: string | null;
  details: Details;
  catalogue: Catalogue;
  cells: ReadonlyMap<string, CellColumn>;
}): ReactNode {
  const scroller = useRef<HTMLDivElement>(null);
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const pad = useTokenPx("--spacing-pad");
  const head = useTokenPx("--spacing-control");
  // the scroller's room sets how many cards fit a line (1280 until measured), and their width
  const room = (useElementWidth(scroller) || 1280) - 2 * pad;
  // as many as come nearest the chosen size, sharing the line
  const perLine = Math.max(1, Math.round((room + GAP) / (size + GAP)));
  const width = Math.floor((room - (perLine - 1) * GAP) / perLine);
  const picture = pictureHeight(width);
  const card = picture + useWordsHeight(details, false) + 2;
  const lines = useMemo(() => linesOf(rows, groups, folded, { perLine }), [rows, groups, folded, perLine]);
  const sizeOf = useCallback((i: number) => (lines[i]?.kind === "group" ? head : card + GAP), [lines, head, card]);
  const virtual = useVirtual({ scroller, count: lines.length, size: sizeOf, overscan: 3 });
  // ungrouped, the cards start a gap below the toolbar; a group's heading is its own margin
  const top0 = groups === null ? GAP : 0;
  const toggle = (path: string) =>
    setFolded((before) => {
      const next = new Set(before);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const tick = useCallback((id: string) => compare?.toggle(id), [compare]);

  return (
    <div
      ref={scroller}
      data-testid="gallery"
      data-selecting={selecting}
      data-scroller="list"
      style={{ overflowAnchor: "none" }}
      className="relative min-h-0 flex-1 overflow-auto overscroll-contain"
    >
      <div style={{ height: virtual.total + top0 + pad }} className="relative">
        {virtual.items.map(({ index, start }) => {
          const line = lines[index];
          if (line === undefined) return null;
          if (line.kind === "group") {
            return (
              <button
                key={`g${line.group.path}`}
                type="button"
                data-group={line.group.path}
                aria-expanded={line.open}
                onClick={() => toggle(line.group.path)}
                style={{
                  top: start + top0,
                  height: head,
                  paddingInlineStart: `calc(${String(pad)}px + ${String(line.depth)} * var(--spacing-indent))`,
                }}
                className={cn(
                  interactive({ focus: "inside", fill: "quiet" }),
                  "absolute inset-x-0 flex items-center gap-1.5 pr-pad text-left text-body font-strong",
                  line.depth === 0 && "border-t first:border-t-0",
                )}
              >
                <ChevronRightIcon
                  aria-hidden="true"
                  className={cn("size-icon-xs text-muted-foreground transition-transform", line.open && "rotate-90")}
                />
                <span className="font-normal text-muted-foreground">{groupTitle(line.group)}</span>
                <span>{line.group.label}</span>
                <Badge variant="secondary" className="tabular-nums">
                  {line.group.count}
                </Badge>
              </button>
            );
          }
          return (
            <div
              key={`c${line.rows[0]?.id ?? index}`}
              style={{ top: start + top0, left: pad, height: card }}
              className="absolute flex gap-3"
            >
              {line.rows.map((row) => (
                <GalleryCard
                  key={row.id}
                  row={row}
                  width={width}
                  picture={picture}
                  href={rowHref(row)}
                  ticked={compare === null ? null : compare.has(row.id)}
                  selected={selected !== null && membersOf(row).includes(selected)}
                  onTick={tick}
                  selecting={selecting}
                  details={details}
                  catalogue={catalogue}
                  cells={cells}
                />
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}
