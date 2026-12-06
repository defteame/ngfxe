// SPDX-License-Identifier: MPL-2.0
// The list's rows in its view: what the query waits for or failed to read, the empty list, or the table, the gallery,
// the timeline or the sentences.

import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { cn } from "@ngfxe/ui-kit/utils";

import { clearFilters } from "../../../model/chips.ts";
import type { Details } from "../../../model/details.ts";
import type { Catalogue, FieldDef } from "../../../model/fields.ts";
import { quote } from "../../../model/filter.ts";
import type { Group, ListState, SortKey } from "../../../model/list.ts";
import { DEFAULT_PARTS } from "../../../model/search.ts";
import { CARD_PX, THUMB_PX, type ThumbSize } from "../../../model/thumbs.ts";
import type { Row } from "../../../model/wire.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { usePref } from "../../../store/prefs.ts";
import { Failed } from "../../../shared/ui/Failed.tsx";
import { Waiting } from "../../../shared/ui/Waiting.tsx";
import type { ListingOf } from "../useListing.ts";
import { Gallery } from "./Gallery.tsx";
import { SearchHits } from "./SearchHits.tsx";
import { Table } from "./Table.tsx";
import { Timeline } from "./Timeline.tsx";

/** The next sort after a heading's press: none, ascending, descending, none; with Shift the other keys stay. */
function nextSort(sort: readonly SortKey[], field: string, add: boolean): SortKey[] {
  const at = sort.findIndex((k) => k.field === field);
  const before = sort[at];
  const next: SortKey | null =
    before === undefined ? { field, desc: false } : before.desc ? null : { field, desc: true };
  if (add && at >= 0) return sort.flatMap((k, i) => (i === at ? (next === null ? [] : [next]) : [k]));
  const rest = add ? sort : [];
  return next === null ? [...rest] : [...rest, next];
}

export function Results(props: {
  list: "products" | "hardware";
  catalogue: Catalogue;
  state: ListState;
  setState: (next: ListState) => void;
  hrefFor: (next: ListState) => string;
  listed: ListingOf;
  noun: readonly [one: string, many: string];
  columns: readonly FieldDef[];
  rowHref: (row: Row) => string;
  linkFields: readonly string[];
  size: ThumbSize;
  details: Details | null;
  compare: CompareSet | null;
  selecting: boolean;
  /** The rows have pictures: the table may show them. */
  rich: boolean;
}): ReactNode {
  const { state, setState, listed, catalogue } = props;
  const { listing } = listed;
  const [widths, setWidths] = usePref(`widths.${props.list}`);
  const groupTitle = (group: Group) => `${catalogue.get(group.field)?.title ?? group.field}:`;
  const waiting = listed.needs.filter((n) => n.read.status !== "error");
  const failed = listed.needs.filter((n) => n.read.status === "error");
  // what the query waits for: padded to the page's edge in the table's place, and as it stands in the sentences' view,
  // whose own box pads it (so its callout starts where the results do)
  const needsIn = (padded: boolean) =>
    listed.needs.length === 0 ? null : (
      <div className={cn("flex flex-col gap-2", padded && "p-pad")} data-testid="query-waits">
        {failed.length === 0 ? (
          <Waiting>Reading {waiting.map((n) => n.title).join(", ")}…</Waiting>
        ) : (
          failed.map((n) => (
            <Failed key={n.key} error={n.read.error} onRetry={n.read.retry}>
              {n.failed}
            </Failed>
          ))
        )}
      </div>
    );
  const needs = needsIn(true);
  const others = listed.failed.map((n) => (
    <Failed key={n.key} error={n.read.error} onRetry={n.read.retry}>
      {n.failed}
    </Failed>
  ));
  const view = listing.view;
  let body: ReactNode;
  if (view === "search") {
    body = (
      <SearchHits
        rows={listing.shown}
        hitsOf={listing.hitsOf}
        words={listed.words}
        parts={state.within ?? DEFAULT_PARTS}
        onParts={(within) =>
          setState({ ...state, within: within.join(",") === DEFAULT_PARTS.join(",") ? null : within })
        }
        total={listed.search.total}
        loading={listed.search.status === "loading"}
        error={listed.search.error}
        onRetry={listed.search.retry}
        needs={needsIn(false)}
        catalogue={catalogue}
        compare={props.compare}
        selecting={props.selecting}
      />
    );
  } else if (needs !== null) body = needs;
  else if (listing.passing.length === 0 && view !== "timeline") {
    body = (
      <div className="p-pad">
        <Empty variant="row">
          <span>No {props.noun[0]} passes these filters.</span>
          <Button variant="outline" size="sm" onClick={() => setState(clearFilters(state))}>
            Remove all
          </Button>
        </Empty>
      </div>
    );
  } else if (view === "gallery" && props.details !== null) {
    body = (
      <Gallery
        rows={listing.shown}
        groups={listing.groups}
        groupTitle={groupTitle}
        size={CARD_PX[props.size]}
        rowHref={props.rowHref}
        compare={props.compare}
        selecting={props.selecting}
        selected={state.open}
        details={props.details}
        catalogue={catalogue}
        cells={listed.cells}
      />
    );
  } else if (view === "timeline" && listing.options.axis !== undefined && props.details !== null) {
    const axis = listing.options.axis;
    body = (
      <Timeline
        rows={listing.shown}
        groups={listing.groups}
        groupTitle={state.group[0] === undefined ? null : (catalogue.get(state.group[0])?.title ?? null)}
        axis={axis}
        lineage={state.lineage}
        rowById={listing.byId}
        rowHref={props.rowHref}
        undatedHref={props.hrefFor({ ...state, view: "table", q: `${state.q} no:${quote(axis.id)}`.trim() })}
        thumb={THUMB_PX[props.size]}
        selected={state.open}
        compare={props.compare}
        selecting={props.selecting}
        details={props.details}
        catalogue={catalogue}
        cells={listed.cells}
      />
    );
  } else {
    body = (
      <Table
        rows={listing.shown}
        groups={listing.groups}
        groupTitle={groupTitle}
        columns={props.columns}
        cells={listed.cells}
        unread={listed.unread}
        sort={state.sort}
        onSort={(field, add) => setState({ ...state, sort: nextSort(state.sort, field, add) })}
        widths={widths}
        onResize={(field, width) => setWidths((before) => ({ ...before, [field]: width }))}
        rowHref={props.rowHref}
        linkFields={props.linkFields}
        picture={props.rich && state.pictures ? THUMB_PX[props.size] : null}
        compare={props.compare}
        selecting={props.selecting}
        label={`The ${props.noun[1]}`}
        selected={props.rich ? state.open : null}
        members={listing.members}
      />
    );
  }
  return (
    <>
      {others.length > 0 ? <div className="flex flex-col gap-2 px-pad pt-2">{others}</div> : null}
      {body}
    </>
  );
}
