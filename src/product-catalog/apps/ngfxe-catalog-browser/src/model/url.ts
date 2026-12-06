// SPDX-License-Identifier: MPL-2.0
// A list's state as the URL query, so a view is a link. Default values are left out, so an unfiltered list's URL is
// bare.
//
//     ?q=has:camera&f.family=upp&f.family=wd2&x.category=terminal&r.year=2003..2005&sort=family,-year&group=family
//      &cols=designator,model,year&view=gallery&thumb=l&deep=1&ref=RM-37&axis=announced&open=RM-37&tab=hardware
//
// - `q` the query box's text; `deep=1` makes free text also search the statements and notes;
// - `f.<field>=<value>` a ticked facet value, once per value; `x.<field>=<value>` a value marked *not*; an empty value
//   means "none";
// - `r.<field>=<min>..<max>` a range (either end may be empty);
// - `sort` the sort keys in order, `-` for descending; `group` one or two fields to group by;
// - `cols` the table's columns; `view` `table` (default), `gallery` or `timeline`; `thumb` the thumbnail size (`s`,
//   `m`, `l`, `xl`); `pictures=1` a picture in each of the table's rows; `details.gallery`, `details.timeline` what the
//   cards show (a preset's name, or fields joined by commas); without `thumb` or `details.*`, the person's last choice
//   applies;
// - `ref` the reference product type for the similarity fields; `axis` the timeline's date field;
// - `open` the product type open in the side panel, `tab` its tab (`model/tabs.ts`; Facts by default);
// - `variants=apart` one row per product type (by default a model's types fold into one); `lineage=0` hides the
//   timeline's lineage arrows; `in` the parts the sentence search reads (`account`, `notable`, `spec`, `facts`;
//   default the first three).

import { CARD_VIEWS, detailsText, readDetails } from "./details.ts";
import { type ListState, VIEWS, type View, emptyState } from "./list.ts";
import { SEARCH_PARTS, type SearchPart } from "./search.ts";
import { tabOf } from "./tabs.ts";
import { readThumb } from "./thumbs.ts";

const list = (text: string) => text.split(",").filter((x) => x !== "");

/** Reads a list's state from a URL query; a missing or unreadable value is the default. */
export function readState(params: URLSearchParams): ListState {
  const s = emptyState();
  s.q = params.get("q") ?? "";
  s.deep = params.get("deep") === "1";
  for (const [key, value] of params) {
    if (key.startsWith("f.") || key.startsWith("x.")) {
      const field = key.slice(2);
      if (field === "") continue;
      const sel = (s.facets[field] ??= { include: [], exclude: [] });
      const into = key.startsWith("f.") ? sel.include : sel.exclude;
      if (!into.includes(value)) into.push(value);
    } else if (key.startsWith("r.")) {
      const field = key.slice(2);
      const cut = value.indexOf("..");
      if (field === "" || cut < 0) continue;
      const min = value.slice(0, cut);
      const max = value.slice(cut + 2);
      if (min !== "" || max !== "") s.ranges[field] = { min: min === "" ? null : min, max: max === "" ? null : max };
    }
  }
  s.sort = list(params.get("sort") ?? "")
    .map((k) => (k.startsWith("-") ? { field: k.slice(1), desc: true } : { field: k, desc: false }))
    .filter((k) => k.field !== "");
  s.group = list(params.get("group") ?? "").slice(0, 2);
  const cols = params.get("cols");
  s.cols = cols === null ? null : list(cols);
  const view = params.get("view") as View | null;
  s.view = view !== null && VIEWS.includes(view) ? view : "table";
  s.thumb = readThumb(params.get("thumb"));
  s.pictures = params.get("pictures") === "1";
  s.open = params.get("open");
  s.tab = tabOf(params.get("tab"));
  for (const v of CARD_VIEWS) s.details[v] = readDetails(params.get(`details.${v}`));
  s.ref = params.get("ref");
  s.axis = params.get("axis");
  s.variants = params.get("variants") === "apart" ? "apart" : "folded";
  s.lineage = params.get("lineage") !== "0";
  const within = params.get("in");
  if (within !== null) {
    const parts = list(within).filter((p): p is SearchPart => (SEARCH_PARTS as readonly string[]).includes(p));
    s.within = parts.length === 0 ? null : parts;
  }
  return s;
}

/** Writes a list's state as a URL query: only values that differ from the default, in a fixed order. */
export function writeState(s: ListState): URLSearchParams {
  const p = new URLSearchParams();
  if (s.q.trim() !== "") p.set("q", s.q);
  if (s.deep) p.set("deep", "1");
  for (const field of Object.keys(s.facets).sort()) {
    const sel = s.facets[field];
    for (const v of sel?.include ?? []) p.append(`f.${field}`, v);
    for (const v of sel?.exclude ?? []) p.append(`x.${field}`, v);
  }
  for (const field of Object.keys(s.ranges).sort()) {
    const r = s.ranges[field];
    if (r !== undefined && (r.min !== null || r.max !== null)) p.set(`r.${field}`, `${r.min ?? ""}..${r.max ?? ""}`);
  }
  if (s.sort.length > 0) p.set("sort", s.sort.map((k) => (k.desc ? "-" : "") + k.field).join(","));
  if (s.group.length > 0) p.set("group", s.group.join(","));
  if (s.cols !== null) p.set("cols", s.cols.join(","));
  if (s.view !== "table") p.set("view", s.view);
  if (s.thumb !== null) p.set("thumb", s.thumb);
  if (s.pictures) p.set("pictures", "1");
  for (const v of CARD_VIEWS) {
    const d = s.details[v];
    if (d !== null) p.set(`details.${v}`, detailsText(d));
  }
  if (s.ref !== null && s.ref !== "") p.set("ref", s.ref);
  if (s.axis !== null && s.axis !== "") p.set("axis", s.axis);
  if (s.variants === "apart") p.set("variants", "apart");
  if (!s.lineage) p.set("lineage", "0");
  if (s.within !== null && s.within.length > 0) p.set("in", s.within.join(","));
  if (s.open !== null && s.open !== "") {
    p.set("open", s.open);
    if (s.tab !== "facts") p.set("tab", s.tab);
  }
  return p;
}

/** A list's state as the text after `?` (empty for the default state). */
export function stateQuery(s: ListState): string {
  // a URL query may hold colons, commas and slashes, and a field term reads better with them unescaped
  return writeState(s).toString().replace(/%3A/gi, ":").replace(/%2C/gi, ",").replace(/%2F/gi, "/");
}
