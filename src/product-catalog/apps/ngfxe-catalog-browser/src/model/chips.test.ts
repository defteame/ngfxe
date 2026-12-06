// SPDX-License-Identifier: MPL-2.0
// Filter chips over the test catalog: one per facet value, range, query term and likeness reference, in panel order
// then query order; their labels; a chip's ✕ removing only its filter; Clear all keeping how the list is shown.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { activeFilters, clearFilters, filterLabel, removeFilter } from "./chips.ts";
import { productCatalogue } from "./fields.ts";
import { type ListState, applyFilters, emptyState } from "./list.ts";
import { readState, stateQuery } from "./url.ts";

const { index } = (await catalogOf(FIXTURE)).current;
const catalogue = productCatalogue(index);
/** A list's state from a URL query. */
const at = (query: string): ListState => readState(new URLSearchParams(query));
const chips = (s: ListState) => activeFilters(s, catalogue).map(filterLabel);

describe("the filters in force", () => {
  it("are a chip each: a facet's values ticked and marked not, a range, the query's terms, the reference", () => {
    const s = at(
      "q=has:photo year>=2003 -category:car-phone&f.family=upp&f.family=tiku&x.ui=S40 2nd&r.weight_g=88..92&ref=ZA-1&view=gallery",
    );
    expect(chips(s)).toEqual([
      // facets and ranges in panel order (weight before family), ticked before excluded
      "Weight (g): 88 – 92",
      "Family: UPP",
      "Family: TIKU",
      "not UI: S40 2nd",
      // then the query terms in order, each labelled
      "has: photo",
      "Year ≥ 2003",
      "not Category: car-phone",
      "likeness to ZA-1",
    ]);
    // each chip's kind
    expect(activeFilters(s, catalogue).map((f) => f.where.kind)).toEqual([
      "range",
      "facet",
      "facet",
      "facet",
      "query",
      "query",
      "query",
      "ref",
    ]);
  });

  it("say each form of the query in words, or as written where words would not say it", () => {
    const one = (q: string) => chips(at(`q=${encodeURIComponent(q)}`));
    expect(one("6610")).toEqual(["“6610”"]);
    expect(one("text:torch")).toEqual(["text: torch"]);
    expect(one("no:photo -has:firmware")).toEqual(["no: photo", "no: firmware"]);
    expect(one("has:camera,fm")).toEqual(["has: camera or fm"]);
    expect(one("family:upp,tiku")).toEqual(["Family: UPP or TIKU"]);
    expect(one("year:2003..2005 year:..2004 weight_g<100")).toEqual([
      "Year: 2003 – 2005",
      "Year: … – 2004",
      "Weight (g) < 100",
    ]);
    expect(one("released>=2004-Q2 ui~s40")).toEqual(["Released ≥ Q2 2004", "UI contains s40"]);
    expect(one("NOT family:upp category!=car-phone")).toEqual(["not Family: UPP", "not Category: car-phone"]);
    // brackets, `OR` and an unknown field: shown as typed
    expect(one("(family:upp OR has:camera) flavour:blue")).toEqual(["(family:upp OR has:camera)", "flavour:blue"]);
    expect(one("rf:a OR rf:b")).toEqual(["rf:a OR rf:b"]);
    // a half-typed term filters nothing and gets no chip
    expect(one("family: ")).toEqual([]);
  });

  it("leave out a facet or a range of a field the list has not, which filters nothing", () => {
    expect(chips(at("f.flavour=blue&r.depth_m=1..2&f.category=phone"))).toEqual(["Category: phone"]);
  });
});

describe("a chip's ✕ and Clear all", () => {
  const s = at(
    "q=has:camera family:upp&f.category=phone&f.category=car-phone&x.ui=S40 2nd&r.year=2003..2005&ref=ZA-1&group=family",
  );
  const take = (label: string) => {
    const f = activeFilters(s, catalogue).find((c) => filterLabel(c) === label);
    if (f === undefined) throw new Error(`no chip ${label}`);
    return stateQuery(removeFilter(s, f));
  };

  it("unticks a facet's value, and the facet goes with its last one", () => {
    expect(take("Category: phone")).toBe(
      "q=has:camera+family:upp&f.category=car-phone&x.ui=S40+2nd&r.year=2003..2005&group=family&ref=ZA-1",
    );
    expect(take("not UI: S40 2nd")).toBe(
      "q=has:camera+family:upp&f.category=phone&f.category=car-phone&r.year=2003..2005&group=family&ref=ZA-1",
    );
    const one = at("f.ui=S40 1st");
    const [only] = activeFilters(one, catalogue);
    if (only === undefined) throw new Error("no chip");
    expect(removeFilter(one, only).facets).toEqual({});
  });

  it("takes a range off, a reference off, and a term out of the query's text", () => {
    expect(take("Year: 2003 – 2005")).toBe(
      "q=has:camera+family:upp&f.category=phone&f.category=car-phone&x.ui=S40+2nd&group=family&ref=ZA-1",
    );
    expect(take("likeness to ZA-1")).toBe(
      "q=has:camera+family:upp&f.category=phone&f.category=car-phone&x.ui=S40+2nd&r.year=2003..2005&group=family",
    );
    expect(
      removeFilter(s, activeFilters(s, catalogue).find((f) => filterLabel(f) === "has: camera") ?? never()).q,
    ).toBe("family:upp");
    expect(
      removeFilter(s, activeFilters(s, catalogue).find((f) => filterLabel(f) === "Family: UPP") ?? never()).q,
    ).toBe("has:camera");
  });

  it("takes off what it says: the rows without one chip's filter are the rows of the others", () => {
    const rows = (st: ListState) => applyFilters(index.products, st, { catalogue }).rows.map((r) => r.id);
    const wide = at("q=has:camera&f.category=phone&r.year=2003..2005");
    for (const f of activeFilters(wide, catalogue)) {
      const rest = activeFilters(wide, catalogue).filter((g) => g.key !== f.key);
      // removing a chip leaves exactly the others
      expect(activeFilters(removeFilter(wide, f), catalogue).map((g) => g.key)).toEqual(rest.map((g) => g.key));
      expect(rows(removeFilter(wide, f)).length).toBeGreaterThanOrEqual(rows(wide).length);
    }
  });

  it("Clear all takes every filter off and keeps how the list is shown", () => {
    const cleared = clearFilters({ ...s, deep: true, view: "gallery", sort: [{ field: "year", desc: true }] });
    expect(activeFilters(cleared, catalogue)).toEqual([]);
    expect(stateQuery(cleared)).toBe("deep=1&sort=-year&group=family&view=gallery");
    expect(clearFilters(emptyState())).toEqual(emptyState());
  });
});

function never(): never {
  throw new Error("no such chip");
}
