// SPDX-License-Identifier: MPL-2.0
// A list page (the product types or the inventory): its facets, docked at the start or as a sheet; its toolbar and its
// rows; for the product types, the side panel at the end. The state is the address (`useListing.ts`).

import { type KeyboardEvent, type ReactNode, useMemo, useState } from "react";

import type { Catalogue, FieldDef } from "../../model/fields.ts";
import type { ListState } from "../../model/list.ts";
import { viewOf } from "../../model/listing.ts";
import type { ListName } from "../../model/routes.ts";
import { stateQuery } from "../../model/url.ts";
import type { Row } from "../../model/wire.ts";
import type { CompareSet } from "../../store/prefs.ts";
import { WithPanel } from "../panel/index.ts";
import { usePictureSize, useDetails } from "./choices.ts";
import { Facets } from "./facets/Facets.tsx";
import { FacetsPlace } from "./facets/FacetsPlace.tsx";
import { useFacetsPlace } from "./facets/place.ts";
import { Toolbar } from "./toolbar/Toolbar.tsx";
import { useListState, useListing } from "./useListing.ts";
import { Results } from "./views/Results.tsx";

export interface ListPageProps {
  list: ListName;
  /** The list's state, as its route gives it. */
  state: ListState;
  /** The list's bare address opens another view than the table (`model/views.ts`). */
  opens: boolean;
  catalogue: Catalogue;
  rows: readonly Row[];
  rowHref: (row: Row) => string;
  linkFields: readonly string[];
  /** The rows have pictures and dates: the gallery, the timeline, the sentences and the side panel. */
  rich: boolean;
  /** The comparison Select ticks; null where the rows are not compared. */
  compare: CompareSet | null;
  noun: readonly [one: string, many: string];
  placeholder: string;
  /** The page's head over the list. */
  head?: ReactNode;
}

export function ListPage(props: ListPageProps): ReactNode {
  const { list, catalogue, rich, compare } = props;
  const { state, setState, hrefFor, query, address } = useListState(list, props.state, props.opens);
  const [selecting, setSelecting] = useState(false);
  const [size, keepSize] = usePictureSize(state.thumb);
  const [gallery, keepGallery] = useDetails("gallery", state.details.gallery);
  const [timeline, keepTimeline] = useDetails("timeline", state.details.timeline);
  const view = viewOf(state, rich);
  const details = !rich ? null : view === "gallery" ? gallery : view === "timeline" ? timeline : null;
  const listed = useListing({ list, catalogue, rows: props.rows, rich, state, address, cards: details });
  const place = useFacetsPlace();
  const columns = useMemo(
    () =>
      (state.cols ?? catalogue.defaultColumns)
        .map((id) => catalogue.get(id))
        .filter((d): d is FieldDef => d !== undefined),
    [state.cols, catalogue],
  );
  const filtering = Object.keys(state.facets).length + Object.keys(state.ranges).length > 0;
  // Escape ends Select before it would close the side panel
  const endSelect = (e: KeyboardEvent) => {
    if (!selecting || e.key !== "Escape" || e.defaultPrevented) return;
    e.preventDefault();
    setSelecting(false);
  };

  const page = (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col" onKeyDown={endSelect}>
      {props.head === undefined ? null : <div className="shrink-0 px-pad pt-4 pb-3">{props.head}</div>}
      <div className="flex min-h-0 flex-1 border-t">
        <FacetsPlace
          place={place}
          onRemoveAll={filtering ? () => setState({ ...state, facets: {}, ranges: {} }) : null}
        >
          <Facets catalogue={catalogue} filtered={listed.listing.filtered} state={state} onState={setState} />
        </FacetsPlace>
        <div className="@container/list flex min-w-0 flex-1 flex-col" data-view={listed.listing.view}>
          <Toolbar
            list={list}
            catalogue={catalogue}
            rich={rich}
            state={state}
            setState={setState}
            query={query}
            listing={listed.listing}
            noun={props.noun}
            placeholder={props.placeholder}
            place={place}
            columns={columns}
            size={size}
            onSize={(thumb) => {
              keepSize(thumb);
              setState({ ...state, thumb });
            }}
            details={details}
            onDetails={(d) => {
              (view === "gallery" ? keepGallery : keepTimeline)(d);
              setState({ ...state, details: { ...state.details, [view === "gallery" ? "gallery" : "timeline"]: d } });
            }}
            // a saved view keeps the pictures' size and the cards' details
            viewQuery={stateQuery(rich ? { ...state, thumb: size, details: { gallery, timeline } } : state)}
            compare={compare}
            selecting={selecting}
            onSelecting={setSelecting}
          />
          <Results
            list={list}
            catalogue={catalogue}
            state={state}
            setState={setState}
            hrefFor={hrefFor}
            listed={listed}
            noun={props.noun}
            columns={columns}
            rowHref={props.rowHref}
            linkFields={props.linkFields}
            size={size}
            details={details}
            compare={compare}
            selecting={selecting}
            rich={rich}
          />
        </div>
      </div>
    </div>
  );

  return rich ? (
    <WithPanel
      panel={{ open: state.open, tab: state.tab }}
      hrefOf={(p) => hrefFor({ ...state, q: query.latest(), ...p })}
    >
      {page}
    </WithPanel>
  ) : (
    page
  );
}
