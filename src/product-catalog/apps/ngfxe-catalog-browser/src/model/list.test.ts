// SPDX-License-Identifier: MPL-2.0
// A list's state on the test catalog's rows: how the query, facets and ranges compose, what facet counts cover,
// sorting, grouping, and the state's round trip through the URL.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { customDetails, presetDetails } from "./details.ts";
import { productCatalogue } from "./fields.ts";
import { foldRows } from "./fold.ts";
import {
  type Group,
  type ListState,
  NONE,
  applyFilters,
  compareValues,
  emptyState,
  facetCounts,
  facetFields,
  facetShown,
  facetValues,
  groupRows,
  isActive,
  rangeExtent,
  similarity,
  sortRows,
  valueLabel,
} from "./list.ts";
import { readState, stateQuery, writeState } from "./url.ts";

const { index } = (await catalogOf(FIXTURE)).current;
const catalogue = productCatalogue(index);
const ctx = { catalogue };
const state = (more: Partial<ListState>): ListState => ({ ...emptyState(), ...more });
const field = (id: string) => {
  const def = catalogue.get(id);
  if (def === undefined) throw new Error(id);
  return def;
};
const ids = (s: Partial<ListState>) => applyFilters(index.products, state(s), ctx).rows.map((r) => r.id);
const counts = (s: Partial<ListState>, id: string) => {
  const st = state(s);
  return facetCounts(applyFilters(index.products, st, ctx), field(id), st.facets[id]).map(
    (c) => `${c.value || "none"} ${c.count}`,
  );
};

describe("filters together", () => {
  it("within a facet the ticked values are alternatives; across facets, the query and the ranges all must hold", () => {
    expect(ids({ facets: { family: { include: ["upp", "tiku"], exclude: [] } } })).toEqual([
      "ZA-1",
      "ZA-2",
      "ZA-3",
      "ZB-10",
      "ZC-5",
      "ZD-7",
    ]);
    expect(
      ids({ facets: { family: { include: ["upp", "tiku"], exclude: [] }, radio: { include: ["gsm"], exclude: [] } } }),
    ).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZB-10", "ZC-5"]);
    expect(
      ids({
        q: "has:camera",
        facets: { family: { include: ["upp", "tiku"], exclude: [] }, radio: { include: ["gsm"], exclude: [] } },
        ranges: { year: { min: "2003", max: "2003" } },
      }),
    ).toEqual(["ZA-1"]);
  });

  it("a value marked not refuses every row that holds it, in a list too", () => {
    expect(ids({ facets: { category: { include: [], exclude: ["car-phone"] } } })).toHaveLength(11);
    expect(ids({ facets: { radio: { include: ["gsm"], exclude: ["wcdma"] } } })).toEqual([
      "XA-1",
      "ZA-1",
      "ZA-2",
      "ZA-3",
      "ZB-10",
      "ZC-5",
      "ZE-9",
    ]);
    // the kinds facet: a tick requires a kind of hardware, a not excludes it
    expect(ids({ facets: { kinds: { include: ["camera"], exclude: ["bluetooth"] } } })).toEqual(["ZA-1", "ZA-2"]);
    expect(ids({ facets: { kinds: { include: [], exclude: ["soc"] } } })).toEqual(["ZE-9"]);
    // a yes/no field, and the empty value (`NONE`) as a value
    expect(ids({ facets: { firmware: { include: ["no"], exclude: [] } } })).toEqual([
      "XA-2",
      "ZB-10",
      "ZE-9",
      "YB-200",
    ]);
    expect(ids({ facets: { ui: { include: [NONE], exclude: [] } } })).toEqual(["XA-1", "XA-2", "ZE-9"]);
    expect(ids({ facets: { "hw.rf": { include: [NONE], exclude: [] } } })).toEqual([
      "XA-1",
      "XA-2",
      "ZB-10",
      "ZE-9",
      "YA-100",
      "YA-101",
      "YB-200",
    ]);
    expect(ids({ facets: { "hw.rf": { include: ["rf-alpha", "rf-beta"], exclude: ["rf-beta"] } } })).toEqual([
      "ZA-1",
      "ZC-5",
    ]);
  });

  it("a range holds its ends, leaves an open end open, and refuses a row with no value", () => {
    expect(ids({ ranges: { year: { min: "2004", max: "2006" } } })).toEqual(["ZA-2", "ZA-3", "ZC-5"]);
    expect(ids({ ranges: { year: { min: null, max: "1999" } } })).toEqual(["XA-1", "XA-2"]);
    expect(ids({ ranges: { builds: { min: "2", max: null } } })).toEqual(["ZA-1", "ZA-2", "ZC-5", "YA-100"]);
    // dates: a year or a quarter as an end covers its whole span
    expect(ids({ ranges: { announced: { min: "2003", max: "2004" } } })).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
    expect(ids({ ranges: { released: { min: null, max: "2003" } } })).toEqual(["ZA-1", "ZD-7"]);
    expect(ids({ ranges: { released: { min: "2004-Q1", max: null } } })).toEqual(["ZA-2", "YA-100", "YA-101"]);
    expect(ids({ ranges: { first_build: { min: "2004-06", max: "2005" } } })).toEqual(["ZA-3", "ZC-5"]);
    // an end that is not a number or a date is ignored
    expect(ids({ ranges: { year: { min: "soon", max: "1999" } } })).toEqual(["XA-1", "XA-2"]);
  });

  it("ignores a facet of a field there is not, and says what the query could not read", () => {
    const filtered = applyFilters(
      index.products,
      state({ q: "flavour:blue", facets: { flavour: { include: ["blue"], exclude: [] } } }),
      ctx,
    );
    expect(filtered.compiled.issues).toHaveLength(1);
    expect(isActive({ include: [], exclude: [] })).toBe(false);
    expect(isActive({ include: [], exclude: ["x"] })).toBe(true);
    expect(isActive({ min: null, max: null })).toBe(false);
    expect(isActive({ min: "1", max: null })).toBe(true);
    expect(isActive(undefined)).toBe(false);
  });
});

describe("a facet's counts", () => {
  it("are over the rows that pass everything but that facet, so they move with the other filters", () => {
    expect(counts({}, "family")).toEqual(["upp 5", "rap 3", "mad 2", "tiku 1", "unknown 1"]);
    // a tick in the facet itself does not hide its other values
    const upp = { facets: { family: { include: ["upp"], exclude: [] } } };
    expect(counts(upp, "family")).toEqual(["upp 5", "rap 3", "mad 2", "tiku 1", "unknown 1"]);
    // and the other facets count what is left
    expect(counts(upp, "radio")).toEqual(["gsm 4", "amps 1", "cdma 1"]);
    expect(counts(upp, "generation")).toEqual(["dct3 0", "dct4 5", "bb5 0"].filter((c) => !c.endsWith(" 0")));
    // another facet's tick, and the query, narrow this one's counts
    expect(counts({ facets: { category: { include: ["phone"], exclude: [] } } }, "family")).toEqual([
      "upp 5",
      "rap 3",
      "mad 1",
      "tiku 1",
      "unknown 1",
    ]);
    expect(counts({ q: "has:camera" }, "family")).toEqual(["upp 2", "rap 1", "tiku 1"]);
    expect(counts({ q: "has:camera", facets: { family: { include: ["rap"], exclude: [] } } }, "family")).toEqual([
      "upp 2",
      "rap 1",
      "tiku 1",
    ]);
    // two facets ticked: each is counted without itself, with the other
    const two = { facets: { family: { include: ["upp"], exclude: [] }, radio: { include: ["cdma"], exclude: [] } } };
    expect(counts(two, "family")).toEqual(["upp 1"]);
    expect(counts(two, "radio")).toEqual(["gsm 4", "amps 1", "cdma 1"]);
    expect(ids(two)).toEqual(["ZD-7"]);
  });

  it("count a list's every entry, nothing as its own value, and keep a chosen value at zero", () => {
    expect(counts({}, "radio")).toEqual(["gsm 9", "wcdma 3", "amps 2", "cdma 1", "tdma 1"]);
    expect(counts({}, "ui")).toEqual(["S40 1st 3", "none 3", "S40 2nd 2", "S60 3rd 2", "S60 3rd FP1 1", "S80 2.0 1"]);
    expect(counts({}, "firmware")).toEqual(["yes 8", "no 4"]);
    expect(counts({ q: "family:mad", facets: { ui: { include: ["S40 1st"], exclude: ["S80 2.0"] } } }, "ui")).toEqual([
      "none 2",
      "S40 1st 0",
      "S80 2.0 0",
    ]);
    // a field with a fixed order keeps it
    expect(counts({}, "category")).toEqual(["phone 11", "car-phone 1"]);
    expect(counts({}, "generation")).toEqual(["dct3 2", "dct4 7", "bb5 3"]);
    expect(counts({}, "hw.pmic")).toEqual(["pow-k 4", "ret 3", "none 3", "pow-e 2"]);
  });

  it("with `every`, list each value the whole list holds, at zero where no row counted holds it", () => {
    const every = (s: Partial<ListState>, id: string) => {
      const st = state(s);
      return facetCounts(applyFilters(index.products, st, ctx), field(id), st.facets[id], { every: true }).map(
        (c) => `${c.value || "none"} ${c.count}`,
      );
    };
    const upp = { facets: { family: { include: ["upp"], exclude: [] } } };
    expect(counts(upp, "generation")).toEqual(["dct4 5"]);
    expect(every(upp, "generation")).toEqual(["dct3 0", "dct4 5", "bb5 0"]);
    expect(every({ q: "has:camera" }, "family")).toEqual(["upp 2", "rap 1", "tiku 1", "mad 0", "unknown 0"]);
    // the same number of values whatever the filters
    for (const id of ["family", "ui", "radio", "hw.pmic", "kinds"]) {
      expect(every({ q: "family:mad" }, id)).toHaveLength(every({}, id).length);
    }
  });

  it("a range says the span of what there is, and how many rows have none", () => {
    const extent = (s: Partial<ListState>, id: string) =>
      rangeExtent(applyFilters(index.products, state(s), ctx), field(id));
    expect(extent({}, "year")).toEqual({ min: "1998", max: "2007", known: 9, unknown: 3 });
    expect(extent({}, "released")).toEqual({ min: "2003", max: "2007-04-30", known: 5, unknown: 7 });
    expect(extent({}, "announced")).toEqual({ min: "2003-06-17", max: "2006-09-26", known: 4, unknown: 8 });
    // the range's own ends do not narrow what it shows; the other filters do
    expect(extent({ ranges: { year: { min: "2004", max: "2005" } } }, "year")).toEqual({
      min: "1998",
      max: "2007",
      known: 9,
      unknown: 3,
    });
    expect(extent({ q: "family:upp", ranges: { year: { min: "2004", max: "2005" } } }, "year")).toEqual({
      min: "2003",
      max: "2004",
      known: 5,
      unknown: 0,
    });
    expect(extent({ q: "family:tiku" }, "builds")).toEqual({ min: null, max: null, known: 0, unknown: 1 });
  });
});

describe("the order", () => {
  const sorted = (...keys: string[]) =>
    sortRows(
      index.products,
      keys.map((k) => (k.startsWith("-") ? { field: k.slice(1), desc: true } : { field: k, desc: false })),
      catalogue,
    ).map((r) => r.id);

  it("is the index's until a key is given; rows a key does not tell apart keep their order", () => {
    expect(sorted()).toEqual(index.products.map((r) => r.id));
    expect(sorted("nothing")).toEqual(index.products.map((r) => r.id));
    expect(sorted("category")).toEqual([
      "XA-1",
      "ZA-1",
      "ZA-2",
      "ZA-3",
      "ZB-10",
      "ZC-5",
      "ZD-7",
      "ZE-9",
      "YA-100",
      "YA-101",
      "YB-200",
      "XA-2",
    ]);
  });

  it("reads digits as numbers, a fixed order as given, and puts nothing last both ways", () => {
    expect(sorted("designator")).toEqual([
      "XA-1",
      "XA-2",
      "YA-100",
      "YA-101",
      "YB-200",
      "ZA-1",
      "ZA-2",
      "ZA-3",
      "ZB-10",
      "ZC-5",
      "ZD-7",
      "ZE-9",
    ]);
    expect(sorted("-designator").slice(0, 3)).toEqual(["ZE-9", "ZD-7", "ZC-5"]);
    expect(sorted("generation").slice(0, 3)).toEqual(["XA-1", "XA-2", "ZA-1"]);
    expect(sorted("-generation").slice(0, 3)).toEqual(["YA-100", "YA-101", "YB-200"]);
    expect(sorted("-category").slice(0, 2)).toEqual(["XA-2", "XA-1"]);
    // no year sorts last in either direction
    expect(sorted("year").slice(-3)).toEqual(["ZB-10", "ZE-9", "YB-200"]);
    expect(sorted("-year").slice(-3)).toEqual(["ZB-10", "ZE-9", "YB-200"]);
    expect(sorted("-year").slice(0, 2)).toEqual(["YA-100", "YA-101"]);
    expect(sorted("builds").slice(-4)).toEqual(["XA-2", "ZB-10", "ZE-9", "YB-200"]);
  });

  it("sorts dates by the earliest day each can mean, unknown last", () => {
    expect(sorted("announced").slice(0, 4)).toEqual(["ZA-1", "ZA-2", "ZA-3", "YA-100"]);
    expect(sorted("-announced").slice(0, 4)).toEqual(["YA-100", "ZA-3", "ZA-2", "ZA-1"]);
    // a bare year sorts at its first day, before that year's months
    expect(sorted("released").slice(0, 5)).toEqual(["ZD-7", "ZA-1", "ZA-2", "YA-100", "YA-101"]);
    // the cards' date: the release, else the announcement, else the first build
    expect(sorted("date").slice(0, 4)).toEqual(["XA-1", "ZD-7", "ZA-1", "ZA-3"]);
    expect(sorted("first_build").slice(0, 3)).toEqual(["XA-1", "ZD-7", "ZA-1"]);
  });

  it("takes several keys, the first first", () => {
    expect(sorted("family", "-year")).toEqual([
      "XA-1",
      "XA-2",
      "YA-100",
      "YA-101",
      "YB-200",
      "ZB-10",
      "ZE-9",
      "ZA-2",
      "ZA-3",
      "ZC-5",
      "ZA-1",
      "ZD-7",
    ]);
    expect(sorted("category", "-builds", "designator").slice(0, 4)).toEqual(["ZA-2", "YA-100", "ZA-1", "ZC-5"]);
  });

  it("compares a field's values by its type", () => {
    expect(compareValues(field("builds"), 2, 10)).toBeLessThan(0);
    expect(compareValues(field("builds"), 2, 10, true)).toBeGreaterThan(0);
    expect(compareValues(field("builds"), null, 10, true)).toBeGreaterThan(0);
    expect(compareValues(field("firmware"), true, false)).toBeLessThan(0);
    expect(compareValues(field("model"), "A100", "a20")).toBeGreaterThan(0);
    expect(compareValues(field("main_asic"), ["ZED8 v2.2"], ["ZED8 v2.2", "ZED8 v2.6"])).toBeLessThan(0);
    expect(compareValues(field("main_asic"), [], ["x"])).toBeGreaterThan(0);
    expect(compareValues(field("released"), "2003", "2003-Q1")).toBeLessThan(0);
  });
});

describe("the groups", () => {
  const outline = (groups: Group[] | null, depth = 0): string[] =>
    (groups ?? []).flatMap((g) => [`${"  ".repeat(depth)}${g.label} (${g.count})`, ...outline(g.kids, depth + 1)]);

  it("are by a field's values in its order, each row in one group, nothing last", () => {
    expect(outline(groupRows(index.products, ["generation"], catalogue))).toEqual([
      "DCT-3 (2)",
      "DCT-4 (7)",
      "BB5 (3)",
    ]);
    // the families in the inventory's order, not the alphabet's; their facet keeps its count order
    expect(outline(groupRows(index.products, ["family"], catalogue))).toEqual([
      "MAD (2)",
      "UPP (5)",
      "TIKU (1)",
      "RAP (3)",
      "unknown (1)",
    ]);
    expect(outline(groupRows(index.products, ["ui"], catalogue)).at(-1)).toBe("none (3)");
    expect(outline(groupRows(index.products, ["year"], catalogue))).toEqual([
      "1998 (1)",
      "1999 (1)",
      "2003 (2)",
      "2004 (3)",
      "2007 (2)",
      "none (3)",
    ]);
    // a list's entries joined form one group: a row is never in two
    expect(outline(groupRows(index.products, ["arrangement"], catalogue))).toEqual([
      "mad (2)",
      "rap (2)",
      "rap + omap2 (1)",
      "tiku (1)",
      "upp (4)",
      "upp + omap1 (1)",
      "none (1)",
    ]);
    expect(outline(groupRows(index.products, ["hw.rf"], catalogue))).toEqual([
      "a CDMA RF set + an RF IC no document names (1)",
      "ALPHA618 (2)",
      "ALPHA618 + BETA73 (1)",
      "BETA73 (1)",
      "none (7)",
    ]);
    expect(outline(groupRows(index.products, ["released_quarter"], catalogue))).toEqual([
      "2003-Q4 (1)",
      "2004-Q1 (1)",
      "2007-Q1 (1)",
      "2007-Q2 (1)",
      "none (8)",
    ]);
    expect(outline(groupRows(index.products, ["firmware"], catalogue))).toEqual(["no (4)", "yes (8)"]);
  });

  it("nest two deep, the rows in the order given", () => {
    const groups = groupRows(index.products, ["generation", "family"], catalogue);
    expect(outline(groups)).toEqual([
      "DCT-3 (2)",
      "  MAD (2)",
      "DCT-4 (7)",
      "  UPP (5)",
      "  TIKU (1)",
      "  unknown (1)",
      "BB5 (3)",
      "  RAP (3)",
    ]);
    const upp = groups?.[1]?.kids?.[0];
    expect(upp).toMatchObject({ field: "family", key: "upp", path: "/dct4/upp" });
    expect(upp?.rows.map((r) => r.id)).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZC-5", "ZD-7"]);
    expect(groups?.[1]?.rows).toHaveLength(7);
  });

  it("are none where no field is known, and skip a field that is not", () => {
    expect(groupRows(index.products, [], catalogue)).toBeNull();
    expect(groupRows(index.products, ["nothing"], catalogue)).toBeNull();
    expect(outline(groupRows(index.products, ["nothing", "category"], catalogue))).toEqual([
      "phone (11)",
      "car-phone (1)",
    ]);
  });
});

describe("values, and likeness", () => {
  it("lists a value as a facet's entries, and words it by the field's labels", () => {
    expect(facetValues(["a", "b"])).toEqual(["a", "b"]);
    expect(facetValues([])).toEqual([NONE]);
    expect(facetValues(null)).toEqual([NONE]);
    expect(facetValues("")).toEqual([NONE]);
    expect(facetValues(true)).toEqual(["yes"]);
    expect(facetValues(0)).toEqual(["0"]);
    expect(valueLabel(field("hw.rf"), "rf-alpha")).toBe("ALPHA618");
    expect(valueLabel(field("generation"), "dct4")).toBe("DCT-4");
    expect(valueLabel(field("family"), NONE)).toBe("none");
    expect(valueLabel(field("ui"), "S40 1st")).toBe("S40 1st");
  });

  it("counts the inventory items two product types share, and that share of what either carries", () => {
    const row = (id: string) => {
      const r = index.products.find((p) => p.id === id);
      if (r === undefined) throw new Error(id);
      return r;
    };
    expect(similarity(row("ZA-1"), row("ZA-1"))).toEqual({ shared: 10, similarity: 100 });
    // ZA-2 carries nine of ZA-1's ten (not the FM receiver) and a second radio chip: 9 of 11
    expect(similarity(row("ZA-1"), row("ZA-2"))).toEqual({ shared: 9, similarity: 82 });
    expect(similarity(row("ZA-2"), row("ZA-1"))).toEqual({ shared: 9, similarity: 82 });
    expect(similarity(row("ZA-1"), row("YA-100"))).toEqual({ shared: 0, similarity: 0 });
    expect(similarity(row("ZE-9"), row("ZE-9"))).toEqual({ shared: 0, similarity: 0 });
  });
});

describe("a list's state in the URL", () => {
  it("is bare at its default, and reads back what it wrote", () => {
    expect(stateQuery(emptyState())).toBe("");
    expect(readState(new URLSearchParams(""))).toEqual(emptyState());
    const s = state({
      q: 'family:upp soc:"ZED8 v3*" has:camera -category:terminal year>=2003',
      deep: true,
      facets: {
        family: { include: ["upp", "wd2"], exclude: [] },
        category: { include: [], exclude: ["terminal"] },
        "hw.rf": { include: ["rf-alpha"], exclude: ["rf-beta"] },
        dsp: { include: ["one DSP, MDI", NONE], exclude: [] },
      },
      ranges: {
        year: { min: "2003", max: "2005" },
        released: { min: "2004-Q2", max: null },
        builds: { min: null, max: "3" },
      },
      sort: [
        { field: "family", desc: false },
        { field: "year", desc: true },
      ],
      group: ["generation", "hw.soc"],
      cols: ["designator", "model", "parts.display"],
      view: "gallery",
      thumb: "l",
      open: "ZA-2",
      details: {
        gallery: customDetails(["model", "date", "parts.display", "badge.category"]),
        timeline: presetDetails("compact"),
      },
      ref: "ZA-1",
      axis: "announced",
    });
    const query = stateQuery(s);
    expect(readState(new URLSearchParams(query))).toEqual(s);
    // the query stays readable in the URL; only what must be escaped is
    expect(query).toContain("q=family:upp+soc:%22ZED8+v3*%22+has:camera+-category:terminal+year%3E%3D2003");
    expect(query).toContain("f.family=upp&f.family=wd2");
    expect(query).toContain("x.category=terminal");
    expect(query).toContain("f.dsp=one+DSP,+MDI&f.dsp=&");
    expect(query).toContain("r.released=2004-Q2..");
    expect(query).toContain("r.builds=..3");
    expect(query).toContain("sort=family,-year");
    expect(query).toContain("group=generation,hw.soc");
    expect(query).toContain(
      "view=gallery&thumb=l&details.gallery=model,date,parts.display,badge.category&details.timeline=compact&ref=ZA-1&axis=announced&open=ZA-2",
    );
  });

  it("takes what is not readable as the default", () => {
    const s = readState(
      new URLSearchParams("view=cards&thumb=huge&group=a,b,c&r.year=2003&r.=1..2&f.=x&sort=,-&cols="),
    );
    expect(s).toMatchObject({
      view: "table",
      thumb: null,
      open: null,
      group: ["a", "b"],
      ranges: {},
      facets: {},
      cols: [],
    });
    expect(s.sort).toEqual([]);
    expect(readState(new URLSearchParams("view=timeline&thumb=xl")).view).toBe("timeline");
    expect(readState(new URLSearchParams("thumb=xl")).thumb).toBe("xl");
    expect(readState(new URLSearchParams("thumb=s&open=RM-37"))).toMatchObject({ thumb: "s", open: "RM-37" });
    expect(readState(new URLSearchParams("pictures=yes")).pictures).toBe(false);
    // an unknown parameter (`size`) is ignored
    expect(readState(new URLSearchParams("size=220")).thumb).toBeNull();
    expect(readState(new URLSearchParams("details.gallery=full")).details).toEqual({
      gallery: presetDetails("full"),
      timeline: null,
    });
    // a value given twice is one value
    expect(readState(new URLSearchParams("f.family=upp&f.family=upp")).facets.family).toEqual({
      include: ["upp"],
      exclude: [],
    });
    expect(writeState(state({ q: "  " })).toString()).toBe("");
  });
});

describe("the lists over schema 5", () => {
  it("counts a cell not written as `[U]`, its own bucket, and a known value beside it", () => {
    expect(counts({}, "form_factor")).toEqual(["bar 3", "fold 1", "none 8"]);
    expect(valueLabel(field("form_factor"), NONE)).toBe("[U] unknown");
    expect(valueLabel(field("account"), NONE)).toBe("[U] not written");
    expect(valueLabel(field("picture_views"), NONE)).toBe("no picture");
    expect(counts({}, "line")).toEqual(["A-series 3", "none 9"]);
    // the span of the weights present, and how many rows have none
    expect(rangeExtent(applyFilters(index.products, state({}), ctx), field("weight_g"))).toEqual({
      min: "88",
      max: "92",
      known: 3,
      unknown: 9,
    });
  });

  it("counts a folded model's types in its group", () => {
    const folded = foldRows(index.products);
    const groups = groupRows(folded, ["generation"], catalogue) ?? [];
    expect(groups.map((g) => `${g.key} ${g.rows.length} ${g.count}`)).toEqual(["dct3 2 2", "dct4 6 7", "bb5 3 3"]);
  });

  it("keeps the fold, the lineage and the search's parts in the address", () => {
    const s = state({ view: "search", variants: "apart", lineage: false, within: ["account", "facts"] });
    expect(stateQuery(s)).toBe("view=search&variants=apart&lineage=0&in=account,facts");
    expect(readState(new URLSearchParams(stateQuery(s)))).toEqual(s);
    expect(readState(new URLSearchParams("in=nothing,facts")).within).toEqual(["facts"]);
    expect(readState(new URLSearchParams("in=nothing")).within).toBeNull();
    expect(readState(new URLSearchParams("variants=sideways")).variants).toBe("folded");
  });
});

describe("a click in the facets moves nothing", () => {
  const SHOWN = 8;
  /** The facet panel drawn from a state: each facet in order, the values it shows before it is expanded
   *  (`facetShown`, chosen ones pinned), and its length. */
  function panel(st: ListState, touched: ReadonlySet<string> = new Set()) {
    const filtered = applyFilters(index.products, st, ctx);
    return facetFields(catalogue)
      .filter((def) => def.facet === "values")
      .map((def) => {
        const sel = st.facets[def.id] ?? { include: [], exclude: [] };
        const counts = facetCounts(filtered, def, sel, { every: true });
        const pinned = new Set([...sel.include, ...sel.exclude, ...touched]);
        return { id: def.id, shown: facetShown(counts, pinned, SHOWN).map((c) => c.value), length: counts.length };
      });
  }
  const tick = (st: ListState, id: string, value: string): ListState => {
    const sel = st.facets[id] ?? { include: [], exclude: [] };
    const include = sel.include.includes(value) ? sel.include.filter((v) => v !== value) : [...sel.include, value];
    const next = { ...sel, include };
    const facets = Object.fromEntries(Object.entries(st.facets).filter(([k]) => k !== id));
    return { ...st, facets: isActive(next) ? { ...facets, [id]: next } : facets };
  };

  it("keeps the facets' order whatever filters: one that filters is not lifted to the top", () => {
    const order = facetFields(catalogue).map((f) => f.id);
    expect(order.slice(0, catalogue.defaultFacets.length)).toEqual(catalogue.defaultFacets);
    expect(panel(state({ facets: { radio: { include: ["gsm"], exclude: [] } } })).map((f) => f.id)).toEqual(
      panel(emptyState()).map((f) => f.id),
    );
  });

  it("keeps the value ticked where it was, its facet's values as they were, and every facet as long", () => {
    // every value of every facet, ticked on an unfiltered and on a filtered list, then unticked
    for (const from of [
      emptyState(),
      state({ q: "has:camera", facets: { category: { include: ["phone"], exclude: [] } } }),
    ]) {
      const before = panel(from);
      for (const facet of before) {
        for (const value of facet.shown) {
          const on = tick(from, facet.id, value);
          const after = panel(on, new Set([value]));
          // the facet clicked in shows the same values in the same order
          expect(after.find((f) => f.id === facet.id)?.shown).toEqual(facet.shown);
          // no facet grows or shrinks, so nothing below the clicked facet moves
          expect(after.map((f) => [f.id, f.shown.length, f.length])).toEqual(
            before.map((f) => [f.id, f.shown.length, f.length]),
          );
          // unticked again (the value touched stays shown), the facet is as it was
          expect(panel(tick(on, facet.id, value), new Set([value])).find((f) => f.id === facet.id)?.shown).toEqual(
            facet.shown,
          );
        }
      }
    }
  });

  it("shows a chosen value among the first ones where it falls, pinned past them in its place where it does not", () => {
    const counts = ["a", "b", "c", "d", "e"].map((value, i) => ({ value, count: 10 - i }));
    const shown = (pinned: string[], room = 3) => facetShown(counts, new Set(pinned), room).map((c) => c.value);
    expect(shown([])).toEqual(["a", "b", "c"]);
    expect(shown(["b"])).toEqual(["a", "b", "c"]);
    // a chosen value beyond the first three: still three shown, in order, the last free one making room
    expect(shown(["e"])).toEqual(["a", "b", "e"]);
    expect(shown(["d", "e"])).toEqual(["a", "d", "e"]);
    // more chosen than room: all of them
    expect(shown(["b", "c", "d", "e"])).toEqual(["b", "c", "d", "e"]);
  });
});
