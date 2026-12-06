// SPDX-License-Identifier: MPL-2.0
// A list page's whole chain in one call, from its rows and state to what it shows: the filters, the sentences' hits,
// the fold, the sort, the groups, the counts and the toolbar's choices. What the chain needs fetched first (fact cells'
// columns, the statements' text, a search) is `listingNeeds`.

import { type ActiveFilter, activeFilters } from "./chips.ts";
import { type Details, detailCells } from "./details.ts";
import type { Catalogue, FieldDef } from "./fields.ts";
import { str } from "./facts.ts";
import { type Issue, compileQuery, needlesOf, parseQuery } from "./filter.ts";
import { foldRows, membersOf } from "./fold.ts";
import {
  type Filtered,
  type Group,
  type ListState,
  type SortKey,
  type View,
  applyFilters,
  groupRows,
  similarity,
  sortRows,
} from "./list.ts";
import type { ListName } from "./routes.ts";
import { DEFAULT_PARTS, type Hit, type SearchPart, type SearchResult } from "./search.ts";
import { type CellColumn, type DeepText, type Row, cellOf } from "./wire.ts";
import { count } from "./words.ts";

export interface ListingContext {
  list: ListName;
  catalogue: Catalogue;
  /** The rows have pictures and dates: the gallery, the timeline and the sentences. */
  rich: boolean;
  /** The fact cells' columns that have arrived. */
  cells: ReadonlyMap<string, CellColumn>;
  /** The statements' and notes' text; null until it has arrived. */
  deep: DeepText | null;
  /** The sentences view's search, once it has answered. */
  hits: SearchResult | null;
  /** The likeness reference, where the state names one. */
  ref?: Row | undefined;
}

export interface ListOptions {
  /** The fields a list can be grouped by, sorted by, and laned by on the timeline (the usual lanes first). */
  group: FieldDef[];
  sort: FieldDef[];
  lanes: FieldDef[];
  /** The date fields some row has, and the timeline's axis among them. */
  axes: FieldDef[];
  axis: FieldDef | undefined;
  /** The order without a sort: by date (the gallery's and the timeline's), else the catalog's. */
  byDate: boolean;
}

export interface Listing {
  /** The view shown: the timeline needs a date field, else the table shows. */
  view: View;
  filtered: Filtered;
  /** The rows that pass, before the fold. */
  passing: readonly Row[];
  /** The rows shown, folded and sorted. */
  shown: readonly Row[];
  groups: Group[] | null;
  counts: { passing: number; all: number; models: number | null };
  issues: readonly Issue[];
  /** The filters in force, as chips. */
  filters: readonly ActiveFilter[];
  /** The rows a query would pass with the current facets: what the query box counts its completions over. */
  completions: (query: string) => readonly Row[];
  options: ListOptions;
  /** A row's hits, its folded types' together. */
  hitsOf: (row: Row) => readonly Hit[];
  /** A folded model's other product types; undefined where rows do not fold. */
  members: ((row: Row) => readonly Row[]) | undefined;
  byId: ReadonlyMap<string, Row>;
}

/** The views a list offers. */
export const viewsOf = (rich: boolean): readonly View[] =>
  rich ? ["table", "gallery", "timeline", "search"] : ["table"];

/** The view asked for, where the list offers it. */
export const viewOf = (state: ListState, rich: boolean): View =>
  viewsOf(rich).includes(state.view) ? state.view : "table";

/** The timeline's usual lanes, offered first. */
const LANES_FIRST = ["line", "generation", "family", "form_factor"];

/** Whether a field's values gather rows, so a list can be grouped by it. */
const groupable = (def: FieldDef) =>
  def.lazy !== true && def.type !== "text" && def.type !== "products" && def.type !== "date";

/** What the chain needs fetched: the fact cells' columns (the table's, the query's, the cards'), the statements'
 *  text, and the sentences view's search (from `address`, the query in the address, not the box's draft). */
export function listingNeeds(
  state: ListState,
  address: string,
  catalogue: Catalogue,
  opts: { rich: boolean; cards: Details | null },
): {
  cells: string[];
  deep: boolean;
  search: { needles: ReturnType<typeof needlesOf>; parts: readonly SearchPart[] } | null;
} {
  const view = viewOf(state, opts.rich);
  const searching = view === "search";
  const wanted = compileQuery(parseQuery(state.q), { catalogue, deepByDefault: state.deep, textAside: searching });
  const columns = (state.cols ?? catalogue.defaultColumns).filter((id) => catalogue.get(id)?.lazy === true);
  const cards =
    opts.cards === null || view === "table"
      ? []
      : detailCells(opts.cards.fields, (id) => catalogue.get(id)?.lazy === true);
  const needles = searching ? needlesOf(parseQuery(address).node, catalogue) : [];
  return {
    cells: [...new Set([...columns, ...wanted.wantCells, ...cards])].sort(),
    deep: opts.rich && wanted.wantDeep,
    search: needles.length === 0 ? null : { needles, parts: state.within ?? DEFAULT_PARTS },
  };
}

/** The list as its page shows it. */
export function deriveListing(all: readonly Row[], state: ListState, ctx: ListingContext): Listing {
  const { catalogue, list, rich, cells, deep } = ctx;
  const asked = viewOf(state, rich);
  const searching = asked === "search";
  const folding = list === "products" && state.variants === "folded";

  // with a reference product type, each row gains its likeness as two fields
  const ref = ctx.ref;
  const rows =
    ref === undefined || list !== "products"
      ? all
      : all.map((row) => ({ ...row, cells: { ...row.cells, ...similarity(row, ref) } }));
  const byId = new Map(rows.map((r) => [r.id, r]));

  const filtered = applyFilters(rows, state, {
    catalogue,
    cells,
    deep,
    deepByDefault: state.deep,
    textAside: searching,
  });
  // the sentences view: only rows with a hit pass
  const hitsById = new Map<string, Hit[]>();
  for (const hit of ctx.hits?.hits ?? []) {
    const of = hitsById.get(hit.id);
    if (of === undefined) hitsById.set(hit.id, [hit]);
    else of.push(hit);
  }
  const passing = searching ? filtered.rows.filter((r) => hitsById.has(r.id)) : filtered.rows;
  const folded = folding ? foldRows(passing) : passing;

  const dateFields = catalogue.fields.filter(
    (f) => f.type === "date" && all.some((r) => str(cellOf(r, f.id)) !== null),
  );
  const axis =
    dateFields.find((f) => f.id === state.axis) ??
    dateFields.find((f) => f.id === "released") ??
    dateFields[0] ??
    catalogue.get("released");
  const view = asked === "timeline" && axis === undefined ? "table" : asked;

  // the gallery and the timeline sort by `date` unless a sort is chosen; the table keeps the catalog's order
  const byDate = rich && view !== "table" && catalogue.get("date") !== undefined;
  const keys: SortKey[] = state.sort.length > 0 ? state.sort : byDate ? [{ field: "date", desc: false }] : [];
  const shown = sortRows(folded, keys, catalogue);
  const groupOptions = catalogue.fields.filter(groupable);

  return {
    view,
    filtered,
    passing,
    shown,
    groups: groupRows(shown, state.group, catalogue),
    counts: {
      passing: passing.length,
      all: rows.length,
      models: folding && shown.length < passing.length ? shown.length : null,
    },
    issues: filtered.compiled.issues,
    // the likeness reference is a filter on the product types' list only
    filters: activeFilters(list === "products" ? state : { ...state, ref: null }, catalogue),
    completions: (q) => applyFilters(rows, { ...state, q }, { catalogue, cells, deep, deepByDefault: state.deep }).rows,
    options: {
      group: groupOptions,
      sort: catalogue.fields.filter((f) => f.lazy !== true),
      lanes: [
        ...LANES_FIRST.map((id) => catalogue.get(id)).filter((f): f is FieldDef => f !== undefined),
        ...groupOptions.filter((f) => !LANES_FIRST.includes(f.id)),
      ],
      axes: dateFields.length > 0 || axis === undefined ? dateFields : [axis],
      axis,
      byDate,
    },
    hitsOf: (row) => membersOf(row).flatMap((id) => hitsById.get(id) ?? []),
    members: folding
      ? (row) =>
          membersOf(row)
            .slice(1)
            .map((id) => byId.get(id))
            .filter((r): r is Row => r !== undefined)
      : undefined,
    byId,
  };
}

/** The count's words: "5 of 12 product types", and the models they fold into ("4 models") where fewer. */
export function countWords(
  counts: Listing["counts"],
  noun: readonly [one: string, many: string],
): { types: string; models: string | null } {
  const [one, many] = noun;
  return {
    types:
      counts.passing === counts.all
        ? count(counts.all, one, many)
        : `${counts.passing.toLocaleString("en")} of ${count(counts.all, one, many)}`,
    models: counts.models === null ? null : count(counts.models, "model"),
  };
}
