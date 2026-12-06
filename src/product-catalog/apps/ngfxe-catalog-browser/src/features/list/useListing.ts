// SPDX-License-Identifier: MPL-2.0
// A list page's state and its rows. The address is the state (`model/routes.ts`): every control writes the next state
// back, replacing the history entry, so the screen is always a link and Back leaves the list. The query box's draft
// filters at once and reaches the address when typing pauses (`query/useQueryDraft.ts`). The rows come from one call of
// the list's chain (`model/listing.ts`) over what it needed fetched.

import { useCallback, useDeferredValue, useEffect, useMemo, useRef } from "react";

import type { Details } from "../../model/details.ts";
import type { Catalogue } from "../../model/fields.ts";
import { TEXT_KEY, cellsKey, searchKey } from "../../model/keys.ts";
import type { ListState } from "../../model/list.ts";
import { type Listing, deriveListing, listingNeeds } from "../../model/listing.ts";
import { type ListName, href } from "../../model/routes.ts";
import { stateQuery } from "../../model/url.ts";
import type { CellColumn, DeepText, Row } from "../../model/wire.ts";
import { type Resource, useLookups, useResource, useResources } from "../../store/hooks.ts";
import { navigate } from "../../shared/lib/router.ts";
import { type QueryDraft, useQueryDraft } from "./query/useQueryDraft.ts";

export interface ListStateOf {
  /** The address's state, with the box's draft as its query. */
  state: ListState;
  /** The address's own query. */
  address: string;
  /** Writes a control's change; one that leaves the query keeps the draft as typed. */
  setState: (next: ListState) => void;
  /** A state's address. */
  hrefFor: (next: ListState) => string;
  query: QueryDraft;
}

export function useListState(list: ListName, committed: ListState, opens: boolean): ListStateOf {
  const hrefFor = useCallback((next: ListState) => href.listQuery(list, stateQuery(next), opens), [list, opens]);
  const write = useCallback((next: ListState) => navigate(hrefFor(next), { replace: true }), [hrefFor]);
  const atAddress = useRef(committed);
  useEffect(() => {
    atAddress.current = committed;
  });
  const query = useQueryDraft(committed.q, (q) => write({ ...atAddress.current, q }));
  const typed = useDeferredValue(query.draft);
  const state = useMemo(() => (typed === committed.q ? committed : { ...committed, q: typed }), [committed, typed]);
  const { latest } = query;
  const setState = useCallback(
    (next: ListState) => write(next.q === state.q ? { ...next, q: latest() } : next),
    [write, state.q, latest],
  );
  return { state, address: committed.q, setState, hrefFor, query };
}

/** A read the list waits for: what it is, and its state. */
export interface Need {
  key: string;
  title: string;
  /** What is said when it fails. */
  failed: string;
  read: Resource<unknown>;
}

export interface ListingOf {
  listing: Listing;
  cells: ReadonlyMap<string, CellColumn>;
  /** The fact cells' columns that could not be read. */
  unread: ReadonlySet<string>;
  /** What the query needs and has not got: waiting, or failed. */
  needs: readonly Need[];
  /** The other reads that failed (a column's, a card's). */
  failed: readonly Need[];
  /** The sentences view's search, and the words it looks for (`within~words` for a cell's). */
  search: Resource<unknown> & { total: number };
  words: readonly string[];
}

const NO_TEXT: DeepText = {};

export function useListing(opts: {
  list: ListName;
  catalogue: Catalogue;
  rows: readonly Row[];
  rich: boolean;
  state: ListState;
  address: string;
  /** The card view's details, where cards show. */
  cards: Details | null;
}): ListingOf {
  const { list, catalogue, rows, rich, state, address, cards } = opts;
  const lookups = useLookups();
  const needs = useMemo(
    () => listingNeeds(state, address, catalogue, { rich, cards }),
    [state, address, catalogue, rich, cards],
  );
  const cellReads = useResources(needs.cells.map(cellsKey));
  const cells = useMemo(() => {
    const out = new Map<string, CellColumn>();
    for (const [key, r] of cellReads) if (r.value !== null) out.set(key.slice("cells/".length), r.value);
    return out;
  }, [cellReads]);
  const deepRead = useResource(needs.deep ? TEXT_KEY : null);
  const found = useResource(needs.search === null ? null : searchKey(needs.search.needles, needs.search.parts));
  // the statements and notes are the product types'; another list's `text:` searches its names alone
  const deep = rich ? deepRead.value : NO_TEXT;
  const ref = state.ref === null ? undefined : lookups.productById.get(state.ref);
  const hits = found.value;
  const listing = useMemo(
    () => deriveListing(rows, state, { list, catalogue, rich, cells, deep, hits, ref }),
    [rows, state, list, catalogue, rich, cells, deep, hits, ref],
  );
  return useMemo(() => {
    const unread = new Set<string>();
    const reads: Need[] = [];
    for (const [key, read] of cellReads) {
      const id = key.slice("cells/".length);
      if (read.status === "error") unread.add(id);
      const title = catalogue.get(id)?.title ?? id;
      reads.push({ key, title, failed: `${title} could not be read`, read });
    }
    const wanted = new Set(listing.filtered.compiled.wantCells.map((id) => cellsKey(id)));
    const queryNeeds = [
      ...reads.filter((r) => wanted.has(r.key as `cells/${string}`)),
      ...(listing.filtered.compiled.wantDeep && rich
        ? [
            {
              key: TEXT_KEY,
              title: "the statements and notes",
              failed: "The statements and notes could not be read",
              read: deepRead,
            },
          ]
        : []),
    ];
    return {
      listing,
      cells,
      unread,
      needs: queryNeeds,
      failed: reads.filter((r) => r.read.status === "error" && !wanted.has(r.key as `cells/${string}`)),
      search: { ...found, total: found.value?.total ?? 0 },
      words: (needs.search?.needles ?? []).map((n) => (n.within === null ? n.text : `${n.within}~${n.text}`)),
    };
  }, [listing, cells, cellReads, catalogue, deepRead, found, rich, needs]);
}
