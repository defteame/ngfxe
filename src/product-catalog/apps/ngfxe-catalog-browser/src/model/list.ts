// SPDX-License-Identifier: MPL-2.0
// A list's state and what it does to the rows: filtering by the query, facets and ranges, facet counts, sorting and
// grouping. Plain data and pure functions; the page keeps the state in the URL (`model/url.ts`).
//
// **Filters compose with AND**: the query, every facet and every range must hold. Within a facet the ticked values are
// alternatives (OR); a value marked *not* excludes every row that holds it.
// **A facet's counts** are over the rows that pass every filter *except that facet*.

import { comparePartialDates, dateWithin, formatPartialDate, parsePartialDate } from "./dates.ts";
import { strs } from "./facts.ts";
import { type Catalogue, type FieldDef } from "./fields.ts";
import type { CardView, Details } from "./details.ts";
import type { ThumbSize } from "./thumbs.ts";
import { type Compiled, type FilterContext, compileQuery, parseQuery } from "./filter.ts";
import { membersOf } from "./fold.ts";
import { type FieldValue, type Row, cellOf } from "./wire.ts";
import type { SearchPart } from "./search.ts";
import { naturalFolded } from "./sort.ts";
import type { ProductTab } from "./tabs.ts";

/** A facet's choice: the values a row must hold one of, and the values it must hold none of. */
export interface FacetSel {
  include: string[];
  exclude: string[];
}

/** A range's ends as written (numbers, or partial dates); null is open. */
export interface RangeSel {
  min: string | null;
  max: string | null;
}

export interface SortKey {
  field: string;
  desc: boolean;
}

/** A list's views; `search` is the Sentences view. */
export type View = "table" | "gallery" | "timeline" | "search";

export const VIEWS: readonly View[] = ["table", "gallery", "timeline", "search"];

export interface ListState {
  /** The query box's text (`model/filter.ts`). */
  q: string;
  /** Free text also searches the statements and notes. */
  deep: boolean;
  facets: Record<string, FacetSel>;
  ranges: Record<string, RangeSel>;
  sort: SortKey[];
  /** The grouping fields: none, one, or two (nested). */
  group: string[];
  /** The table's columns; null is the catalogue's default. */
  cols: string[] | null;
  view: View;
  /** The thumbnail size (`model/thumbs.ts`); null uses the size saved in this browser. */
  thumb: ThumbSize | null;
  /** The table shows each row's picture. */
  pictures: boolean;
  /** The product type open in the side panel, and its tab. */
  open: string | null;
  tab: ProductTab;
  /** What the gallery and timeline cards show (`model/details.ts`); null uses the choice saved in this browser. */
  details: Record<CardView, Details | null>;
  /** The reference product type the `shared` and `similarity` fields are counted against. */
  ref: string | null;
  /** The date field on the timeline's axis; null picks the first field that has dates. */
  axis: string | null;
  /** Whether a model's types fold into one row, card and search result (`model/fold.ts`). */
  variants: "folded" | "apart";
  /** The timeline draws arrows from predecessors to successors. */
  lineage: boolean;
  /** The parts the Sentences view reads; null: the account, the notable facts and the specification. */
  within: SearchPart[] | null;
}

export function emptyState(): ListState {
  return {
    q: "",
    deep: false,
    facets: {},
    ranges: {},
    sort: [],
    group: [],
    cols: null,
    view: "table",
    thumb: null,
    pictures: false,
    open: null,
    tab: "facts",
    details: { gallery: null, timeline: null },
    ref: null,
    axis: null,
    variants: "folded",
    lineage: true,
    within: null,
  };
}

/** The facet value that stands for an empty field. */
export const NONE = "";

/** A value as facet and group strings: its entries, `yes`/`no`, or [[NONE]]. */
export function facetValues(v: FieldValue | undefined): string[] {
  if (v === null || v === undefined || v === "") return [NONE];
  if (Array.isArray(v)) return v.length === 0 ? [NONE] : v;
  if (typeof v === "boolean") return [v ? "yes" : "no"];
  return [String(v)];
}

/** A value's label: the field's label for it, else the value; [[NONE]] as the field's `none` (`[U] unknown`), else
 *  "none". */
export function valueLabel(def: FieldDef | undefined, value: string): string {
  if (value === NONE) return def?.none ?? "none";
  return def?.labels?.[value] ?? value;
}

/** A value as plain text: a list's labels joined, a flag as yes or no, a date at its precision; "" for none. */
export function valueText(def: FieldDef, value: FieldValue | undefined): string {
  if (value === null || value === undefined || value === "") return "";
  if (Array.isArray(value)) return value.map((v) => valueLabel(def, v)).join(", ");
  if (typeof value === "boolean") return value ? "yes" : "no";
  if (typeof value === "number") return def.decimals === undefined ? String(value) : value.toFixed(def.decimals);
  if (def.type === "date") return formatPartialDate(value);
  return valueLabel(def, value);
}

function facetTest(def: FieldDef, sel: FacetSel): (row: Row) => boolean {
  const include = new Set(sel.include);
  const exclude = new Set(sel.exclude);
  return (row) => {
    const values = facetValues(cellOf(row, def.id));
    if (values.some((v) => exclude.has(v))) return false;
    return include.size === 0 || values.some((v) => include.has(v));
  };
}

function rangeTest(def: FieldDef, sel: RangeSel): (row: Row) => boolean {
  if (def.type === "date") {
    const from = sel.min === null ? null : parsePartialDate(sel.min);
    const to = sel.max === null ? null : parsePartialDate(sel.max);
    return (row) => {
      const v = cellOf(row, def.id);
      const d = typeof v === "string" ? parsePartialDate(v) : null;
      return d !== null && dateWithin(d, from, to);
    };
  }
  const lo = sel.min === null || sel.min.trim() === "" ? NaN : Number(sel.min);
  const hi = sel.max === null || sel.max.trim() === "" ? NaN : Number(sel.max);
  return (row) => {
    const v = cellOf(row, def.id);
    return typeof v === "number" && (Number.isNaN(lo) || v >= lo) && (Number.isNaN(hi) || v <= hi);
  };
}

/** Whether a facet's choice or a range filters anything. */
export function isActive(sel: FacetSel | RangeSel | undefined): boolean {
  if (sel === undefined) return false;
  return "include" in sel ? sel.include.length + sel.exclude.length > 0 : sel.min !== null || sel.max !== null;
}

export interface Filtered {
  /** The whole list the filters were applied to. */
  all: readonly Row[];
  /** The rows that pass every filter, in the order given. */
  rows: Row[];
  /** For each active facet or range: the rows that it alone excludes. */
  near: Map<string, Row[]>;
  /** The compiled query: its issues and what it still needs fetched. */
  compiled: Compiled;
}

/** Applies a list's query, facets and ranges to the rows. */
export function applyFilters(all: readonly Row[], state: ListState, ctx: FilterContext): Filtered {
  const compiled = compileQuery(parseQuery(state.q), ctx);
  const tests: [string, (row: Row) => boolean][] = [];
  for (const [field, sel] of Object.entries(state.facets)) {
    const def = ctx.catalogue.get(field);
    if (def !== undefined && isActive(sel)) tests.push([def.id, facetTest(def, sel)]);
  }
  for (const [field, sel] of Object.entries(state.ranges)) {
    const def = ctx.catalogue.get(field);
    if (def !== undefined && isActive(sel)) tests.push([`range:${def.id}`, rangeTest(def, sel)]);
  }
  const rows: Row[] = [];
  const near = new Map<string, Row[]>(tests.map(([id]) => [id, []]));
  for (const row of all) {
    if (!compiled.test(row)) continue;
    let failed: string | null = null;
    let failures = 0;
    for (const [id, test] of tests) {
      if (!test(row)) {
        failures++;
        failed = id;
        if (failures > 1) break;
      }
    }
    if (failures === 0) rows.push(row);
    else if (failures === 1 && failed !== null) near.get(failed)?.push(row);
  }
  return { all, rows, near, compiled };
}

export interface FacetCount {
  value: string;
  count: number;
}

/** Compares two values of a field: by its fixed order, else by label with digits as numbers; [[NONE]] last. */
export function compareFacetValues(def: FieldDef, a: string, b: string): number {
  if (a === b) return 0;
  if (a === NONE) return 1;
  if (b === NONE) return -1;
  if (def.order !== undefined) {
    const i = def.order.indexOf(a);
    const j = def.order.indexOf(b);
    if (i !== j) return (i < 0 ? Infinity : i) - (j < 0 ? Infinity : j);
  }
  return naturalFolded(valueLabel(def, a), valueLabel(def, b));
}

/** A facet's values with counts over the rows that pass every filter but this one, commonest first (or in the
 *  field's fixed order); a chosen value stays listed at zero. With `every`, every value in the whole list is listed,
 *  so a tick elsewhere never changes a facet's length. */
export function facetCounts(
  filtered: Filtered,
  def: FieldDef,
  sel?: FacetSel,
  opts: { every?: boolean } = {},
): FacetCount[] {
  const counts = new Map<string, number>();
  const add = (rows: readonly Row[]) => {
    for (const row of rows) for (const v of facetValues(cellOf(row, def.id))) counts.set(v, (counts.get(v) ?? 0) + 1);
  };
  add(filtered.rows);
  add(filtered.near.get(def.id) ?? []);
  if (opts.every === true)
    for (const row of filtered.all)
      for (const v of facetValues(cellOf(row, def.id))) if (!counts.has(v)) counts.set(v, 0);
  for (const v of [...(sel?.include ?? []), ...(sel?.exclude ?? [])]) if (!counts.has(v)) counts.set(v, 0);
  const out = [...counts].map(([value, count]) => ({ value, count }));
  if (def.order !== undefined) return out.sort((a, b) => compareFacetValues(def, a.value, b.value));
  // where an empty value means unknown (`[U]`), it goes last whatever its count
  const last = (v: string) => (def.none !== undefined && v === NONE ? 1 : 0);
  return out.sort(
    (a, b) => last(a.value) - last(b.value) || b.count - a.count || compareFacetValues(def, a.value, b.value),
  );
}

/** The values a facet shows unexpanded: every pinned value (ticked, marked not, or touched) and the first others up
 *  to `room`, all in the facet's order, so a tick never moves a value or changes how many are shown. */
export function facetShown<T extends { value: string }>(
  counts: readonly T[],
  pinned: ReadonlySet<string>,
  room: number,
): T[] {
  const pins = counts.filter((c) => pinned.has(c.value)).length;
  let free = Math.max(room, pins) - pins;
  return counts.filter((c) => pinned.has(c.value) || free-- > 0);
}

/** The facets in the panel's order: `defaultFacets` first, then the rest in catalogue order. An active facet is
 *  marked, not moved. */
export function facetFields(catalogue: Catalogue): FieldDef[] {
  const usual = (def: FieldDef) => {
    const at = catalogue.defaultFacets.indexOf(def.id);
    return at >= 0 ? at : catalogue.defaultFacets.length;
  };
  return catalogue.fields
    .filter((f) => f.facet !== undefined)
    .map((def, i) => ({ def, i }))
    .sort((a, b) => usual(a.def) - usual(b.def) || a.i - b.i)
    .map((x) => x.def);
}

export interface Extent {
  /** The smallest and largest value, as written, among the rows that pass every filter but this range. */
  min: string | null;
  max: string | null;
  /** How many of those rows have a value, and how many have none. */
  known: number;
  unknown: number;
}

/** What a range facet shows: the span of values present, and how many rows have none. */
export function rangeExtent(filtered: Filtered, def: FieldDef): Extent {
  let min: string | null = null;
  let max: string | null = null;
  let known = 0;
  let unknown = 0;
  const cmp = (a: string, b: string) => (def.type === "date" ? comparePartialDates(a, b) : Number(a) - Number(b));
  for (const rows of [filtered.rows, filtered.near.get(`range:${def.id}`) ?? []]) {
    for (const row of rows) {
      const v = cellOf(row, def.id);
      if (v === null || v === undefined || v === "" || typeof v === "boolean" || Array.isArray(v)) {
        unknown++;
        continue;
      }
      known++;
      const s = String(v);
      if (min === null || cmp(s, min) < 0) min = s;
      if (max === null || cmp(s, max) > 0) max = s;
    }
  }
  return { min, max, known, unknown };
}

/** Compares two values of a field; empty values sort last in either direction (`desc` flips the rest). */
export function compareValues(
  def: FieldDef,
  a: FieldValue | undefined,
  b: FieldValue | undefined,
  desc = false,
): number {
  const empty = (v: FieldValue | undefined) =>
    v === null || v === undefined || v === "" || (Array.isArray(v) && v.length === 0);
  const ea = empty(a);
  const eb = empty(b);
  if (ea || eb) return ea === eb ? 0 : ea ? 1 : -1;
  let c = 0;
  if (typeof a === "number" && typeof b === "number") c = a - b;
  else if (typeof a === "boolean" && typeof b === "boolean") c = Number(b) - Number(a);
  else if (def.type === "date" && typeof a === "string" && typeof b === "string") c = comparePartialDates(a, b);
  else {
    const xs = Array.isArray(a) ? a : [String(a)];
    const ys = Array.isArray(b) ? b : [String(b)];
    for (let i = 0; i < Math.max(xs.length, ys.length) && c === 0; i++) {
      const x = xs[i];
      const y = ys[i];
      if (x === undefined || y === undefined) c = x === undefined ? -1 : 1;
      else if (def.order !== undefined) c = compareFacetValues(def, x, y);
      else c = naturalFolded(valueLabel(def, x), valueLabel(def, y));
    }
  }
  return desc ? -c : c;
}

/** The rows sorted by the keys, the first key first; ties keep the order given. */
export function sortRows(rows: readonly Row[], keys: readonly SortKey[], catalogue: Catalogue): Row[] {
  const defs = keys
    .map((k) => ({ def: catalogue.get(k.field), desc: k.desc }))
    .filter((k): k is { def: FieldDef; desc: boolean } => k.def !== undefined);
  if (defs.length === 0) return [...rows];
  return rows
    .map((row, i) => ({ row, i }))
    .sort((x, y) => {
      for (const { def, desc } of defs) {
        const c = compareValues(def, cellOf(x.row, def.id), cellOf(y.row, def.id), desc);
        if (c !== 0) return c;
      }
      return x.i - y.i;
    })
    .map((x) => x.row);
}

export interface Group {
  /** The field it groups by, and its rows' shared value ([[NONE]] for empty). */
  field: string;
  key: string;
  label: string;
  /** Its ancestors' keys and its own: a stable identity. */
  path: string;
  /** How many product types it holds (a folded model's row counts each type, `model/fold.ts`). */
  count: number;
  /** Its rows; `kids` holds its subgroups, null at the last level. */
  rows: Row[];
  kids: Group[] | null;
}

/** The key a row is grouped under; a list's entries are joined (`rap + omap1`), so a row is in one group only. */
export function groupKey(v: FieldValue | undefined): string {
  const values = facetValues(v);
  return values.length === 1 ? (values[0] ?? NONE) : values.join(" + ");
}

function groupLabel(def: FieldDef, v: FieldValue | undefined): string {
  return facetValues(v)
    .map((x) => valueLabel(def, x))
    .join(" + ");
}

/** The rows grouped by the fields, nested in order; null when no field is known. Rows keep their order; groups follow
 *  the field's order, empty last. */
export function groupRows(
  rows: readonly Row[],
  fields: readonly string[],
  catalogue: Catalogue,
  parent = "",
): Group[] | null {
  const [first, ...rest] = fields;
  const def = first === undefined ? undefined : catalogue.get(first);
  if (def === undefined) return rest.length > 0 ? groupRows(rows, rest, catalogue, parent) : null;
  const groups = new Map<string, Group>();
  for (const row of rows) {
    const key = groupKey(cellOf(row, def.id));
    let g = groups.get(key);
    if (g === undefined) {
      g = {
        field: def.id,
        key,
        label: groupLabel(def, cellOf(row, def.id)),
        path: `${parent}/${key}`,
        count: 0,
        rows: [],
        kids: null,
      };
      groups.set(key, g);
    }
    g.rows.push(row);
    g.count += membersOf(row).length;
  }
  const numeric = def.type === "number";
  const out = [...groups.values()].sort((a, b) => {
    if (a.key === NONE || b.key === NONE) return a.key === b.key ? 0 : a.key === NONE ? 1 : -1;
    if (numeric) return Number(a.key) - Number(b.key);
    if (def.type === "date") return comparePartialDates(a.key, b.key);
    // a fixed order where the field has one (a group of several entries by its first), else by label
    const order = def.groupOrder ?? def.order;
    if (order !== undefined) {
      const first = (g: Group) =>
        facetValues(g.rows[0] === undefined ? undefined : cellOf(g.rows[0], def.id))[0] ?? NONE;
      const c = compareFacetValues({ ...def, order }, first(a), first(b));
      if (c !== 0) return c;
    }
    return naturalFolded(a.label, b.label);
  });
  if (rest.length > 0) {
    for (const g of out) g.kids = groupRows(g.rows, rest, catalogue, g.path);
  }
  return out;
}

/** The inventory items two product rows share, and their Jaccard similarity in per cent. */
export function similarity(a: Row, b: Row): { shared: number; similarity: number } {
  const xs = strs(cellOf(a, "hardware"));
  const ys = new Set(strs(cellOf(b, "hardware")));
  let shared = 0;
  for (const x of new Set(xs)) if (ys.has(x)) shared++;
  const union = new Set(xs).size + ys.size - shared;
  return { shared, similarity: union === 0 ? 0 : Math.round((100 * shared) / union) };
}
