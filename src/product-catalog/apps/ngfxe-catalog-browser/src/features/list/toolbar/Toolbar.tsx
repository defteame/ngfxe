// SPDX-License-Identifier: MPL-2.0
// A list's controls over its rows: the query box and the view; the Filters button, the count and the filters in
// force; then the view's own controls, which a narrow list folds under Options. Every control is a field's height.

import { FunnelIcon, SlidersHorizontalIcon } from "lucide-react";
import { type ReactNode, useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { cn } from "@ngfxe/ui-kit/utils";

import { clearFilters, removeFilter } from "../../../model/chips.ts";
import type { Details } from "../../../model/details.ts";
import type { Catalogue, FieldDef } from "../../../model/fields.ts";
import { type ListState, isActive } from "../../../model/list.ts";
import { type Listing, countWords, viewsOf } from "../../../model/listing.ts";
import type { ListName } from "../../../model/routes.ts";
import type { ThumbSize } from "../../../model/thumbs.ts";
import { stateQuery } from "../../../model/url.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import type { FacetsPlace } from "../facets/place.ts";
import { ActiveFilters } from "../filters/ActiveFilters.tsx";
import type { QueryDraft } from "../query/useQueryDraft.ts";
import { QueryBox } from "../query/QueryBox.tsx";
import { ColumnsDialog } from "./ColumnsDialog.tsx";
import { DetailsMenu } from "./DetailsMenu.tsx";
import { GroupSelect } from "./GroupSelect.tsx";
import { PictureSize } from "./PictureSize.tsx";
import { SelectBar } from "./SelectBar.tsx";
import { SortSelect } from "./SortSelect.tsx";
import { TablePictures } from "./TablePictures.tsx";
import { TimelineSelects } from "./TimelineSelects.tsx";
import { VariantsMenu } from "./VariantsMenu.tsx";
import { ViewSwitch } from "./ViewSwitch.tsx";
import { ViewsMenu } from "./ViewsMenu.tsx";

export function Toolbar(props: {
  list: ListName;
  catalogue: Catalogue;
  rich: boolean;
  state: ListState;
  setState: (next: ListState) => void;
  query: QueryDraft;
  listing: Listing;
  noun: readonly [one: string, many: string];
  placeholder: string;
  place: FacetsPlace;
  columns: readonly FieldDef[];
  size: ThumbSize;
  onSize: (size: ThumbSize) => void;
  /** The cards' details where the view shows cards, and their change. */
  details: Details | null;
  onDetails: (d: Details) => void;
  /** The query a saved view keeps. */
  viewQuery: string;
  compare: CompareSet | null;
  selecting: boolean;
  onSelecting: (on: boolean) => void;
}): ReactNode {
  const { state, setState, listing, catalogue, place } = props;
  const [choosing, setChoosing] = useState(false);
  const [options, setOptions] = useState(false);
  const controls = useId();
  const view = listing.view;
  const filters =
    Object.values(state.facets).filter(isActive).length + Object.values(state.ranges).filter(isActive).length;
  const words = countWords(listing.counts, props.noun);
  return (
    <div className="flex shrink-0 flex-col gap-2 px-pad py-2 hairline-b">
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex min-w-0 flex-1 basis-64">
          <QueryBox
            value={props.query.draft}
            onChange={props.query.setDraft}
            onCommit={props.query.commit}
            issues={listing.issues}
            catalogue={catalogue}
            rowsFor={listing.completions}
            placeholder={props.placeholder}
          />
        </div>
        {props.rich ? (
          <ViewSwitch views={viewsOf(true)} value={view} onChange={(v) => setState({ ...state, view: v })} />
        ) : null}
      </div>
      <ActiveFilters
        lead={
          <>
            {place.docked ? (
              <Button variant="outline" aria-pressed={place.shown} onClick={place.toggle}>
                <FunnelIcon aria-hidden="true" /> Filters
              </Button>
            ) : (
              <Button variant="outline" aria-haspopup="dialog" onClick={() => place.setSheet(true)}>
                <FunnelIcon aria-hidden="true" /> {filters > 0 ? `Filters (${filters})` : "Filters"}
              </Button>
            )}
            <p className="text-body tabular-nums" data-testid="count" aria-live="polite">
              {words.types}
              {words.models === null ? null : (
                <span className="text-muted-foreground" data-testid="models">
                  {" "}
                  · {words.models}
                </span>
              )}
            </p>
          </>
        }
        filters={listing.filters}
        issues={listing.issues}
        onRemove={(f) => setState(removeFilter(state, f))}
        onRemoveAll={() => setState(clearFilters(state))}
        end={
          // in a narrow list the view's controls fold under this button
          <Button
            variant="outline"
            aria-expanded={options}
            aria-controls={controls}
            onClick={() => setOptions(!options)}
            className="ml-auto @3xl/list:hidden"
          >
            <SlidersHorizontalIcon aria-hidden="true" /> Options
          </Button>
        }
      />
      <div
        id={controls}
        className={cn("flex flex-wrap items-center gap-x-4 gap-y-2", !options && "@max-3xl/list:hidden")}
      >
        <div className="flex flex-wrap items-center gap-2">
          {view !== "timeline" ? (
            <SortSelect
              fields={listing.options.sort}
              sort={state.sort}
              byDate={listing.options.byDate}
              onChange={(sort) => setState({ ...state, sort })}
            />
          ) : null}
          {view === "table" || view === "gallery" ? (
            <GroupSelect
              fields={listing.options.group}
              group={state.group}
              onChange={(group) => setState({ ...state, group })}
            />
          ) : null}
          {view === "timeline" && listing.options.axis !== undefined ? (
            <TimelineSelects
              axis={listing.options.axis.id}
              axes={listing.options.axes}
              onAxis={(axis) => setState({ ...state, axis })}
              group={state.group}
              lanes={listing.options.lanes}
              onGroup={(group) => setState({ ...state, group })}
            />
          ) : null}
          {props.list === "products" ? (
            <VariantsMenu value={state.variants} onChange={(variants) => setState({ ...state, variants })} />
          ) : null}
          {props.details !== null ? (
            <DetailsMenu value={props.details} catalogue={catalogue} onChange={props.onDetails} />
          ) : null}
          {view === "table" ? (
            <>
              {props.rich ? (
                <TablePictures on={state.pictures} onChange={(pictures) => setState({ ...state, pictures })} />
              ) : null}
              <Button variant="outline" aria-haspopup="dialog" onClick={() => setChoosing(true)}>
                Columns…
              </Button>
              <ColumnsDialog
                open={choosing}
                onClose={() => setChoosing(false)}
                title="Columns"
                fields={catalogue.fields}
                chosen={props.columns.map((c) => c.id)}
                onChange={(cols) => setState({ ...state, cols })}
                usual="Usual columns"
                onUsual={() => setState({ ...state, cols: null })}
              />
            </>
          ) : null}
          {props.rich && (view === "gallery" || view === "timeline" || (view === "table" && state.pictures)) ? (
            <PictureSize value={props.size} onChange={props.onSize} />
          ) : null}
          {/* Select and Views wrap together, so neither stands alone on a row */}
          <span className="flex flex-wrap items-center gap-2" data-toolbar-end="">
            {props.compare !== null ? (
              <SelectBar on={props.selecting} onChange={props.onSelecting} compare={props.compare} />
            ) : null}
            <ViewsMenu list={props.list} query={props.viewQuery} shown={stateQuery({ ...state, open: null })} />
          </span>
        </div>
        {view === "timeline" ? (
          <CheckRow
            data-check="lineage"
            checked={state.lineage}
            onCheckedChange={(on) => setState({ ...state, lineage: on === true })}
            note="An arrow from a phone to the one its specification says followed it"
          >
            Lineage
          </CheckRow>
        ) : null}
        {props.rich && view !== "search" ? (
          <CheckRow checked={state.deep} onCheckedChange={(on) => setState({ ...state, deep: on === true })}>
            Search statements and notes too
          </CheckRow>
        ) : null}
      </div>
    </div>
  );
}
