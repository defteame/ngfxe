// SPDX-License-Identifier: MPL-2.0
// The chips under the list's query box, one per filter in force, plus *Remove all*. Chips are derived from the list's
// state on every change, and a chip's ✕ yields the state without its filter, so the chips, facet panel, query box and
// URL always agree. A query term is removed by editing the query text (`withoutTerm`).

import { formatPartialDate, parsePartialDate } from "./dates.ts";
import type { Catalogue, FieldDef } from "./fields.ts";
import { type Node, type QueryTerm, queryTerms, withoutTerm } from "./filter.ts";
import { type ListState, facetFields, isActive, valueLabel } from "./list.ts";

/** Where a filter is set: a facet value, a range, a query term or the likeness reference. */
export type Where =
  | { kind: "facet"; field: string; value: string; exclude: boolean }
  | { kind: "range"; field: string }
  | { kind: "query"; term: QueryTerm }
  | { kind: "ref" };

/** A filter in force as its chip shows it: `name`, `sep` and `value` ("UI", ": ", "S40 2nd"), with `not` for an
 *  excluded value or a negated term. */
export interface ActiveFilter {
  /** The chip's key, stable while the filter is in force. */
  key: string;
  where: Where;
  /** The field's title or the query word (`has`, `no`, `text`); empty for free text and for a term shown as typed. */
  name: string;
  sep: string;
  value: string;
  not: boolean;
  /** Whether the term is shown as typed (brackets, `OR`, an unknown field). */
  written: boolean;
}

/** A chip's full label, such as "not UI: S40 2nd". */
export function filterLabel(f: ActiveFilter): string {
  return `${f.not ? "not " : ""}${f.name}${f.sep}${f.value}`;
}

const OPS: Record<string, string> = { "<": " < ", "<=": " ≤ ", ">": " > ", ">=": " ≥ ", "~": " contains " };

/** A field value as shown: its label if it has one (an item's name for its id, `UPP` for `upp`), a date formatted,
 *  else the value. */
function valueWords(def: FieldDef | undefined, value: string): string {
  if (def === undefined) return value;
  if (def.type === "date" && parsePartialDate(value) !== null) return formatPartialDate(value);
  return def.labels?.[value] ?? def.labels?.[value.toLowerCase()] ?? value;
}

/** A range as shown: "2003 – 2005", or "… – 2005" with an open end. */
function rangeWords(def: FieldDef | undefined, min: string | null, max: string | null): string {
  const end = (v: string | null) => (v === null || v === "" ? "…" : valueWords(def, v));
  return `${end(min)} – ${end(max)}`;
}

type Said = Pick<ActiveFilter, "name" | "sep" | "value" | "not" | "written">;

/** A query term's chip label, or null when it has none (the term is then shown as typed). */
function sayTerm(node: Node, catalogue: Catalogue): Said | null {
  const plain = { not: false, written: false };
  switch (node.t) {
    case "not": {
      const kid = node.kid;
      // `-has:photo` is `no:photo`, and `-no:photo` is `has:photo`
      if (kid.t === "has") return { ...plain, name: "no", sep: ": ", value: kid.name };
      if (kid.t === "or" && kid.kids.every((k) => k.t === "has"))
        return {
          ...plain,
          name: "no",
          sep: ": ",
          value: kid.kids.map((k) => k.name).join(" or "),
        };
      if (kid.t === "not") return sayTerm(kid.kid, catalogue);
      const inner = sayTerm(kid, catalogue);
      return inner === null || inner.not ? null : { ...inner, not: true };
    }
    case "has":
      return { ...plain, name: "has", sep: ": ", value: node.name };
    case "text":
      return node.deep
        ? { ...plain, name: "text", sep: ": ", value: node.text }
        : { ...plain, name: "", sep: "", value: `“${node.text}”` };
    case "or": {
      // comma alternatives: `has:camera,fm`, `text:a,b` (a field's, `family:upp,wd2`, are one node)
      if (node.kids.every((k) => k.t === "has"))
        return {
          ...plain,
          name: "has",
          sep: ": ",
          value: node.kids.map((k) => k.name).join(" or "),
        };
      if (node.kids.every((k) => k.t === "text" && k.deep))
        return {
          ...plain,
          name: "text",
          sep: ": ",
          value: node.kids.map((k) => (k.t === "text" ? k.text : "")).join(" or "),
        };
      return null;
    }
    case "field": {
      const def = catalogue.get(node.field);
      if (def === undefined) return null;
      const ranged = (def.type === "number" || def.type === "date") && node.op === ":";
      const value = node.values
        .map((v) => {
          if (ranged && v.includes("..")) {
            const [a = "", b = ""] = v.split("..");
            return rangeWords(def, a, b);
          }
          return valueWords(def, v);
        })
        .join(" or ");
      return { ...plain, name: def.title, sep: OPS[node.op] ?? ": ", value };
    }
    case "and":
      return null;
  }
}

function termFilter(term: QueryTerm, catalogue: Catalogue): ActiveFilter {
  const said = sayTerm(term.node, catalogue) ?? { name: "", sep: "", value: term.text, not: false, written: true };
  return { key: `q.${term.from}.${term.text}`, where: { kind: "query", term }, ...said };
}

/** Every filter in force, in chip order: facet values and ranges in the panel's order (ticked values before excluded
 *  ones), then the query terms in order, then the likeness reference. A facet or range on a field the list lacks
 *  filters nothing and gets no chip. */
export function activeFilters(state: ListState, catalogue: Catalogue): ActiveFilter[] {
  const out: ActiveFilter[] = [];
  const panel = facetFields(catalogue).map((f) => f.id);
  const rank = (field: string) => {
    const at = panel.indexOf(catalogue.get(field)?.id ?? field);
    return at >= 0 ? at : panel.length + catalogue.fields.findIndex((f) => f.id === field);
  };
  const fields = [...new Set([...Object.keys(state.facets), ...Object.keys(state.ranges)])].sort(
    (a, b) => rank(a) - rank(b),
  );
  for (const field of fields) {
    const def = catalogue.get(field);
    if (def === undefined) continue;
    const sel = state.facets[field];
    if (sel !== undefined) {
      for (const [values, exclude] of [
        [sel.include, false],
        [sel.exclude, true],
      ] as const) {
        for (const value of values) {
          out.push({
            key: `${exclude ? "x" : "f"}.${field}.${value}`,
            where: { kind: "facet", field, value, exclude },
            name: def.title,
            sep: ": ",
            value: valueLabel(def, value),
            not: exclude,
            written: false,
          });
        }
      }
    }
    const range = state.ranges[field];
    if (range !== undefined && isActive(range)) {
      out.push({
        key: `r.${field}`,
        where: { kind: "range", field },
        name: def.title,
        sep: ": ",
        value: rangeWords(def, range.min, range.max),
        not: false,
        written: false,
      });
    }
  }
  for (const term of queryTerms(state.q)) out.push(termFilter(term, catalogue));
  if (state.ref !== null && state.ref !== "") {
    out.push({
      key: "ref",
      where: { kind: "ref" },
      name: "likeness to",
      sep: " ",
      value: state.ref,
      not: false,
      written: false,
    });
  }
  return out;
}

/** The list's state without one filter; a facet left with no value is removed. */
export function removeFilter(state: ListState, f: ActiveFilter): ListState {
  const where = f.where;
  switch (where.kind) {
    case "facet": {
      const sel = state.facets[where.field];
      if (sel === undefined) return state;
      const next = {
        include: where.exclude ? sel.include : sel.include.filter((v) => v !== where.value),
        exclude: where.exclude ? sel.exclude.filter((v) => v !== where.value) : sel.exclude,
      };
      const facets = Object.fromEntries(Object.entries(state.facets).filter(([k]) => k !== where.field));
      return { ...state, facets: isActive(next) ? { ...facets, [where.field]: next } : facets };
    }
    case "range":
      return {
        ...state,
        ranges: Object.fromEntries(Object.entries(state.ranges).filter(([k]) => k !== where.field)),
      };
    case "query":
      return { ...state, q: withoutTerm(state.q, where.term) };
    case "ref":
      return { ...state, ref: null };
  }
}

/** The list's state with every filter removed. The view, columns, grouping, sort, open product type and search
 *  options stay. */
export function clearFilters(state: ListState): ListState {
  return { ...state, q: "", facets: {}, ranges: {}, ref: null };
}
