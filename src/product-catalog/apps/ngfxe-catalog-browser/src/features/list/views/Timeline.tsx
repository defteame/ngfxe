// SPDX-License-Identifier: MPL-2.0
// The rows on a year axis (`model/timeline.ts`): small cards at their dates, in a lane per group of the list's first
// grouping, and the lineage between them, under its bar (`TimelineBar.tsx`).

import { type ReactNode, useId, useMemo, useRef, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import type { Details } from "../../../model/details.ts";
import type { Catalogue, FieldDef } from "../../../model/fields.ts";
import { membersOf } from "../../../model/fold.ts";
import type { Group } from "../../../model/list.ts";
import { thumbWidth } from "../../../model/thumbs.ts";
import { ZOOMS, axisTicks, layoutTimeline, openingZoom, yearSpan } from "../../../model/timeline.ts";
import type { CellColumn, Row } from "../../../model/wire.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { useElementWidth, useTokenPx } from "../../../shared/lib/virtual.ts";
import { TimelineBar } from "./TimelineBar.tsx";
import { TimelineCard } from "./TimelineCard.tsx";
import { useWordsHeight, wordsWidth } from "./cards.ts";

const LANE_PAD = 10;
const LABEL_W = 148;

export function Timeline(props: {
  rows: readonly Row[];
  /** The list's groups: their first level makes the lanes. */
  groups: readonly Group[] | null;
  groupTitle: string | null;
  axis: FieldDef;
  /** The lineage drawn. */
  lineage: boolean;
  rowById: ReadonlyMap<string, Row>;
  rowHref: (row: Row) => string;
  /** The address that lists the rows without this date. */
  undatedHref: string;
  thumb: number;
  selected: string | null;
  compare: CompareSet | null;
  selecting: boolean;
  details: Details;
  catalogue: Catalogue;
  cells: ReadonlyMap<string, CellColumn>;
}): ReactNode {
  const { rows, groups, axis, details, thumb } = props;
  const id = useId();
  const head = useTokenPx("--spacing-control");
  const words = useWordsHeight(details, true);
  const cardW = thumbWidth(thumb) + wordsWidth(details) + 2;
  const cardH = Math.max(thumb, words) + 2;
  const left = groups === null ? 12 : LABEL_W;
  const box = useRef<HTMLDivElement>(null);
  const room = useElementWidth(box);
  const [asked, setZoom] = useState<number | null>(null);
  const span = useMemo(() => yearSpan(rows, axis.id), [rows, axis.id]);
  const zoom = asked ?? openingZoom(span, room, left, cardW);
  const perYear = ZOOMS[zoom] ?? 130;
  const row = cardH + 10;
  const layout = useMemo(
    () =>
      layoutTimeline(
        rows,
        groups,
        axis.id,
        { cardW, cardH, row, lanePad: LANE_PAD, left, head, perYear },
        props.rowById,
      ),
    [rows, groups, axis.id, cardW, cardH, row, left, head, perYear, props.rowById],
  );
  const shownTypes = rows.reduce((n, r) => n + membersOf(r).length, 0);
  const undated = shownTypes - (layout?.placedTypes ?? 0);
  const ticking = props.selecting && props.compare !== null;
  const tick = (rowId: string) => props.compare?.toggle(rowId);

  const bar = (
    <TimelineBar
      links={layout === null || !props.lineage ? null : layout.arrows.length}
      placed={layout?.placedTypes ?? 0}
      undated={undated}
      undatedHref={props.undatedHref}
      zoom={zoom}
      onZoom={setZoom}
    />
  );

  if (layout === null) {
    return (
      <div ref={box} className="flex min-h-0 flex-1 flex-col" data-testid="timeline" data-selecting={props.selecting}>
        {bar}
        <p className="m-auto max-w-md p-8 text-center text-body text-muted-foreground">
          None of these product types has a date under {axis.title}. Choose another date above, or remove a filter.
        </p>
      </div>
    );
  }

  const { years, quarters } = axisTicks(layout.from, layout.to, perYear);
  const width = left + layout.width + 24;
  const height = head + layout.height + 16;
  const xOf = (year: number) => left + (year - layout.from) * perYear;
  return (
    <div ref={box} className="flex min-h-0 flex-1 flex-col" data-testid="timeline" data-selecting={props.selecting}>
      {bar}
      <div data-scroller="list" className="relative min-h-0 flex-1 overflow-auto overscroll-contain">
        <div style={{ width, height }} className="relative">
          {/* the lineage: over the lanes, under the cards */}
          {props.lineage && layout.arrows.length > 0 ? (
            <svg
              width={width}
              height={height}
              aria-hidden="true"
              data-testid="lineage"
              className="pointer-events-none absolute top-0 left-0 z-(--z-raised) text-primary"
            >
              <defs>
                <marker
                  id={`${id}-head`}
                  viewBox="0 0 10 10"
                  refX="9"
                  refY="5"
                  markerWidth="7"
                  markerHeight="7"
                  orient="auto"
                >
                  <path d="M0 0 L10 5 L0 10 z" fill="currentColor" />
                </marker>
              </defs>
              {layout.arrows.map((a) => (
                <path
                  key={a.key}
                  data-lineage={a.key}
                  d={a.d}
                  fill="none"
                  stroke="currentColor"
                  strokeOpacity={0.75}
                  strokeWidth={1.5}
                  strokeDasharray="5 4"
                  markerEnd={`url(#${id}-head)`}
                >
                  <title>{a.words}</title>
                </path>
              ))}
            </svg>
          ) : null}
          {layout.lanes.map((lane, i) => (
            <div
              key={lane.key}
              data-lane={lane.label}
              style={{ top: head + lane.top, height: lane.height }}
              className={cn("absolute inset-x-0 border-b", i % 2 === 1 && "bg-muted/30")}
            >
              {years.map((y) => (
                <div key={y} style={{ left: xOf(y) }} className="absolute inset-y-0 border-l" />
              ))}
              {groups !== null ? (
                <div
                  data-group={lane.key}
                  style={{ width: LABEL_W }}
                  className="sticky left-0 z-(--z-chrome) flex h-full flex-col gap-0.5 border-r bg-background px-3 pt-2.5"
                >
                  <span className="truncate text-body font-strong" title={lane.label}>
                    {lane.label}
                  </span>
                  <span className="text-note text-muted-foreground tabular-nums">{lane.count}</span>
                </div>
              ) : null}
              {lane.items.map((p) => (
                <TimelineCard
                  key={p.row.id}
                  placed={p}
                  left={left + p.x}
                  top={LANE_PAD + p.line * row}
                  width={cardW}
                  height={cardH}
                  thumb={thumb}
                  axisTitle={axis.title}
                  href={props.rowHref(p.row)}
                  selected={props.selected !== null && membersOf(p.row).includes(props.selected)}
                  ticking={ticking}
                  ticked={ticking && props.compare?.has(p.row.id) === true}
                  onTick={tick}
                  details={details}
                  catalogue={props.catalogue}
                  cells={props.cells}
                />
              ))}
            </div>
          ))}
          {/* last in the DOM, so it covers the lane labels on the same layer */}
          <div
            data-testid="timeline-head"
            style={{ height: head }}
            className="sticky top-0 z-(--z-chrome) bg-background hairline-b"
          >
            {groups !== null ? (
              <div
                style={{ width: LABEL_W, height: head }}
                className="sticky left-0 z-(--z-raised) flex items-center border-r bg-background px-3 text-note text-muted-foreground"
              >
                {props.groupTitle}
              </div>
            ) : null}
            {years.map((y) => (
              <div
                key={y}
                style={{ left: xOf(y), height: head }}
                className="absolute top-0 flex items-center border-l pl-1.5 text-note tabular-nums"
              >
                {y}
              </div>
            ))}
            {quarters
              ? years.slice(0, -1).flatMap((y) =>
                  [2, 3, 4].map((q) => (
                    <div
                      key={`${y}q${q}`}
                      style={{ left: xOf(y + (q - 1) / 4), height: head / 2 }}
                      className="absolute bottom-0 border-l pl-1 text-micro text-muted-foreground"
                    >
                      Q{q}
                    </div>
                  )),
                )
              : null}
          </div>
        </div>
      </div>
    </div>
  );
}
