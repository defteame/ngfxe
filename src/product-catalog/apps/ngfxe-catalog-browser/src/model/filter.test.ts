// SPDX-License-Identifier: MPL-2.0
// The filter language on the test catalog's rows: what each form matches, how terms compose, the issues of a query
// that cannot be fully parsed, and the query box's completions.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { hardwareCatalogue, productCatalogue } from "./fields.ts";
import {
  type FilterContext,
  compileQuery,
  completeQuery,
  matcher,
  needlesOf,
  parseQuery,
  queryTerms,
  quote,
  unquote,
  withoutTerm,
  withoutTermAt,
  withoutText,
} from "./filter.ts";
import { readState, stateQuery } from "./url.ts";
import { SHIPPED_VIEWS } from "./views.ts";

const catalog = await catalogOf(FIXTURE);
const { index } = catalog.current;
const catalogue = productCatalogue(index);
const ctx: FilterContext = { catalogue };

/** The designators a query matches, in index order. */
function ids(query: string, context: FilterContext = ctx): string[] {
  const compiled = compileQuery(parseQuery(query), context);
  return index.products.filter(compiled.test).map((p) => p.id);
}
const issues = (query: string, context: FilterContext = ctx) =>
  compileQuery(parseQuery(query), context).issues.map((i) => i.message);

const ALL = ["XA-1", "XA-2", "ZA-1", "ZA-2", "ZA-3", "ZB-10", "ZC-5", "ZD-7", "ZE-9", "YA-100", "YA-101", "YB-200"];

describe("a field term", () => {
  it("holds where the field has the value: the whole value, any case, `*` any run, commas alternatives", () => {
    expect(ids("family:upp")).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZC-5", "ZD-7"]);
    expect(ids("family=UPP")).toEqual(ids("family:upp"));
    expect(ids("family:up")).toEqual([]);
    expect(ids("family:up*")).toEqual(ids("family:upp"));
    expect(ids("family:upp,tiku")).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZB-10", "ZC-5", "ZD-7"]);
    expect(ids("gen:bb5")).toEqual(["YA-100", "YA-101", "YB-200"]);
    expect(ids("generation:dct3")).toEqual(["XA-1", "XA-2"]);
    expect(ids('model:"C400 Communicator"')).toEqual(["ZC-5"]);
    expect(ids("model:c400*")).toEqual(["ZC-5"]);
    expect(ids("designator:za-?")).toEqual([]);
  });

  it("holds for a list where one entry does, and names an inventory item by its id or its name", () => {
    expect(ids('asic:"ZED8 v2.6"')).toEqual(["ZA-2", "ZC-5"]);
    expect(ids('main_asic:"ZED8 v2*"')).toEqual(["ZA-1", "ZA-2", "ZC-5", "ZD-7"]);
    expect(ids("nodes:omap1")).toEqual(["ZC-5"]);
    expect(ids("radio:wcdma")).toEqual(["YA-100", "YA-101", "YB-200"]);
    expect(ids("names:a110i")).toEqual(["ZA-2"]);
    expect(ids("aliases:za-2x")).toEqual(["ZA-2"]);
    // the hardware by kind: `soc` is the kind's field, `rf` the radio chips'
    expect(ids("soc:zed8-v2")).toEqual(["ZA-1", "ZA-2", "ZC-5", "ZD-7"]);
    expect(ids('soc:"ZED8 v3*"')).toEqual(["ZA-3"]);
    expect(ids("rf:rf-beta")).toEqual(["ZA-2", "ZA-3"]);
    expect(ids("rf:BETA73")).toEqual(["ZA-2", "ZA-3"]);
    expect(ids("hw.rf:rf-alpha,rf-beta")).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZC-5"]);
    expect(ids("hw:bt-one")).toEqual(["ZB-10", "ZC-5", "YA-100"]);
    expect(ids("tuner:fm-one")).toEqual(["ZA-1"]);
    expect(ids('bands:"GSM 850"')).toEqual(["ZA-2", "ZB-10", "YA-100", "YA-101"]);
    // an empty value matches an empty field
    expect(ids('ui:""')).toEqual(["XA-1", "XA-2", "ZE-9"]);
  });

  it("`~` holds where the value contains the text", () => {
    expect(ids("model~00")).toEqual(["XA-1", "XA-2", "ZA-1", "ZA-3", "ZB-10", "ZC-5", "ZD-7", "ZE-9"]);
    expect(ids("ui~s60")).toEqual(["YA-100", "YA-101", "YB-200"]);
    expect(ids("rf~alpha")).toEqual(["ZA-1", "ZA-2", "ZC-5"]);
    expect(ids("category~car")).toEqual(["XA-2"]);
  });

  it("compares numbers, and takes a range", () => {
    expect(ids("builds>=2")).toEqual(["ZA-1", "ZA-2", "ZC-5", "YA-100"]);
    expect(ids("builds:3")).toEqual(["ZA-2"]);
    expect(ids("builds=1")).toEqual(["XA-1", "ZA-3", "ZD-7", "YA-101"]);
    expect(ids("builds<2")).toEqual(ids("builds=1"));
    expect(ids("year>=2006")).toEqual(["YA-100", "YA-101"]);
    expect(ids("year:2003..2004")).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZC-5", "ZD-7"]);
    expect(ids("year:..1999")).toEqual(["XA-1", "XA-2"]);
    expect(ids("year:2007..")).toEqual(["YA-100", "YA-101"]);
    expect(ids("year!=2003")).toEqual(ALL.filter((id) => id !== "ZA-1" && id !== "ZD-7"));
    // a row with no number matches no comparison
    expect(ids("year<3000").includes("ZE-9")).toBe(false);
  });

  it("compares dates as spans, at the precision they are written", () => {
    expect(ids("announced:2003")).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("announced:2003-Q2")).toEqual(["ZA-1"]);
    expect(ids("announced:2003-06")).toEqual(["ZA-1"]);
    expect(ids("announced>=2004")).toEqual(["ZA-3", "YA-100"]);
    expect(ids("announced<2004")).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("released>=2004-Q1")).toEqual(["ZA-2", "YA-100", "YA-101"]);
    expect(ids("released<=2004")).toEqual(["ZA-1", "ZA-2", "ZD-7"]);
    expect(ids("released>2003")).toEqual(["ZA-2", "YA-100", "YA-101"]);
    // a day, and a year: the day is within its month and its year
    expect(ids("released:2007-04")).toEqual(["YA-101"]);
    expect(ids("released:2003")).toEqual(["ZA-1", "ZD-7"]);
    expect(ids("announced:2003..2004")).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
    expect(ids("released:2004..")).toEqual(["ZA-2", "YA-100", "YA-101"]);
    expect(ids("first_build:2004")).toEqual(["ZA-1", "ZA-2", "ZC-5"]);
    expect(ids("first_build<2000")).toEqual(["XA-1"]);
  });

  it("takes yes or no for a field that is one or the other", () => {
    expect(ids("firmware:yes")).toEqual(["XA-1", "ZA-1", "ZA-2", "ZA-3", "ZC-5", "ZD-7", "YA-100", "YA-101"]);
    expect(ids("fw:no")).toEqual(["XA-2", "ZB-10", "ZE-9", "YB-200"]);
  });
});

describe("`has:` and `no:`", () => {
  it("hold for a field that is there, hardware of a kind, and what a list is asked about", () => {
    expect(ids("has:camera")).toEqual(["ZA-1", "ZA-2", "ZB-10", "YA-100"]);
    expect(ids("has:bluetooth")).toEqual(["ZB-10", "ZC-5", "YA-100"]);
    expect(ids("no:soc")).toEqual(["ZE-9"]);
    expect(ids("has:firmware")).toEqual(ids("firmware:yes"));
    expect(ids("has:builds")).toEqual(ids("firmware:yes"));
    expect(ids("has:released")).toEqual(["ZA-1", "ZA-2", "ZD-7", "YA-100", "YA-101"]);
    expect(ids("-has:released has:announced")).toEqual(["ZA-3"]);
    expect(ids("has:date")).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZD-7", "YA-100", "YA-101"]);
    expect(ids("has:ui")).toEqual(ALL.filter((id) => !["XA-1", "XA-2", "ZE-9"].includes(id)));
    expect(ids("has:conflicts")).toEqual(["ZA-2"]);
    expect(ids("has:questions")).toEqual(["ZA-2"]);
    expect(ids("no:documents")).toEqual(["ZE-9"]);
    // no photo in the test catalog
    expect(ids("has:photo")).toEqual([]);
    expect(ids("has:camera,bluetooth")).toEqual(["ZA-1", "ZA-2", "ZB-10", "ZC-5", "YA-100"]);
    expect(ids("-no:camera")).toEqual(ids("has:camera"));
  });
});

describe("free text", () => {
  it("is matched against the names and the parts by every name the inventory prints", () => {
    expect(ids("a110")).toEqual(["ZA-2"]);
    expect(ids("ZA-")).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
    expect(ids("communicator")).toEqual(["ZC-5"]);
    expect(ids('"nokia a1"')).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("alpha618")).toEqual(["ZA-1", "ZA-2", "ZC-5"]);
    expect(ids("9200002")).toEqual(["ZA-2", "ZA-3"]);
    expect(ids("s60")).toEqual(["YA-100", "YA-101", "YB-200"]);
    // a statement's words are not names
    expect(ids("torch")).toEqual([]);
  });

  it("searches the statements and notes with `text:`, or everywhere once the deep search is on", () => {
    const wants = compileQuery(parseQuery("text:torch"), ctx);
    expect(wants.wantDeep).toBe(true);
    expect(index.products.filter(wants.test)).toEqual([]);
    const deep: FilterContext = { catalogue, deep: catalog.deepText() };
    expect(ids("text:torch", deep)).toEqual(["ZA-1"]);
    expect(ids('text:"remark the search can find"', deep)).toEqual(["ZA-1"]);
    expect(ids("text:bulletin", deep)).toEqual(["ZA-2"]);
    expect(ids("torch", deep)).toEqual([]);
    expect(ids("torch", { ...deep, deepByDefault: true })).toEqual(["ZA-1"]);
    // the names still match while the text is being fetched
    const waiting = compileQuery(parseQuery("a110"), { catalogue, deepByDefault: true });
    expect(waiting.wantDeep).toBe(true);
    expect(index.products.filter(waiting.test).map((p) => p.id)).toEqual(["ZA-2"]);
  });

  it("searches a fact cell once its column is fetched, and says which column it waits for", () => {
    const waiting = compileQuery(parseQuery("parts.display~130x130 has:parts.camera"), ctx);
    expect(waiting.wantCells.sort()).toEqual(["parts.camera", "parts.display"]);
    expect(index.products.filter(waiting.test)).toEqual([]);
    const cells = new Map([
      ["parts.display", catalog.cells("parts.display") ?? {}],
      ["parts.camera", catalog.cells("parts.camera") ?? {}],
      ["parts.unusual", catalog.cells("parts.unusual") ?? {}],
    ]);
    const fetched: FilterContext = { catalogue, cells };
    expect(ids("parts.display~130x130", fetched)).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("parts.display~ACTIVE-matrix", fetched)).toEqual(["ZA-3", "ZB-10", "YA-100", "YA-101", "YB-200"]);
    expect(ids('parts.camera:"none"', fetched)).toEqual([
      "XA-1",
      "XA-2",
      "ZA-3",
      "ZC-5",
      "ZD-7",
      "ZE-9",
      "YA-101",
      "YB-200",
    ]);
    expect(ids("parts.camera:*accelerator", fetched)).toEqual(["ZA-1", "ZA-2"]);
    // notes are searched too; `has:` means a statement whose value is not null
    expect(ids('parts.unusual~"search can find"', fetched)).toEqual(["ZA-1"]);
    expect(ids("has:parts.display", fetched)).toEqual(
      ALL.filter((id) => !["XA-1", "XA-2", "ZC-5", "ZD-7", "ZE-9"].includes(id)),
    );
    expect(issues("parts.display>3", fetched)).toEqual([
      '`parts.display` is text: `parts.display~word` or `parts.display:"whole statement"`',
    ]);
  });
});

describe("terms together", () => {
  it("are all required side by side; `-` negates; `OR` is the alternative; brackets group", () => {
    expect(ids("family:upp has:camera -category:car-phone year>=2003")).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("family:upp AND has:camera")).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("-family:upp")).toEqual(ALL.filter((id) => !ids("family:upp").includes(id)));
    expect(ids("!family:upp")).toEqual(ids("-family:upp"));
    expect(ids("NOT family:upp")).toEqual(ids("-family:upp"));
    expect(ids("--family:upp")).toEqual(ids("family:upp"));
    expect(ids("family:tiku OR family:mad")).toEqual(["XA-1", "XA-2", "ZB-10"]);
    expect(ids("family:tiku | family:mad")).toEqual(["XA-1", "XA-2", "ZB-10"]);
    // AND binds tighter than OR
    expect(ids("family:mad category:phone OR family:tiku")).toEqual(["XA-1", "ZB-10"]);
    expect(ids("family:mad (category:phone OR family:tiku)")).toEqual(["XA-1"]);
    expect(ids("(family:mad OR family:tiku) -category:car-phone")).toEqual(["XA-1", "ZB-10"]);
    expect(ids("-(family:upp OR family:rap)")).toEqual(["XA-1", "XA-2", "ZB-10", "ZE-9"]);
    expect(ids("NOT (has:firmware OR category:car-phone)")).toEqual(["ZB-10", "ZE-9", "YB-200"]);
    expect(ids("")).toEqual(ALL);
    expect(ids("   ")).toEqual(ALL);
  });
});

describe("a query that cannot be read whole", () => {
  it("says what and where, and applies the rest", () => {
    const parsed = parseQuery("family:upp flavour:blue");
    const compiled = compileQuery(parsed, ctx);
    expect(compiled.issues).toEqual([
      { from: 11, to: 23, message: "no field is called `flavour`; to search for the text itself, quote it" },
    ]);
    // the unknown term still filters, as free text; the rest applies
    expect(index.products.filter(compiled.test)).toEqual([]);
    expect(ids('family:upp "flavour:blue"')).toEqual([]);
    expect(issues('family:upp "flavour:blue"')).toEqual([]);

    expect(issues("family:")).toEqual(["`family:` has no value yet"]);
    expect(ids("family: category:car-phone")).toEqual(ids("category:car-phone"));
    expect(issues("builds>many")).toEqual(["`many` is not a number"]);
    expect(issues("year:2003..soon")).toEqual(["`2003..soon` is not a range of numbers (`2003..2005`)"]);
    expect(issues("released>=spring")).toEqual(["`spring` is not a date (`2003`, `2003-Q2`, `2003-06`, `2003-06-17`)"]);
    expect(issues("family>upp")).toEqual(["`family` is not a number or a date: `family:value` or `family~text`"]);
    expect(issues("firmware:perhaps")).toEqual(["`firmware` is yes or no"]);
    expect(issues("has:wings")).toEqual(["`has:wings`: no field or kind of hardware is called `wings`"]);
    expect(issues("(family:upp")).toEqual(["a bracket that is not closed"]);
    expect(ids("(family:upp")).toEqual(ids("family:upp"));
    expect(issues("family:upp)")).toEqual(["a closing bracket with none open"]);
    expect(issues("family:upp OR")).toEqual(["`OR` with nothing after it"]);
    expect(issues("NOT")).toEqual(["`NOT` with nothing after it"]);
    expect(ids("family:upp OR")).toEqual(ids("family:upp"));
  });
});

describe("a value as it is written", () => {
  it("is quoted where a space, a comma or a bracket would end or split it", () => {
    for (const value of [
      "upp",
      "S40 1st",
      "one DSP, MDI",
      "S40 1st (96x65)",
      'the "Alpha"',
      "back\\slash",
      "-dash",
      "a|b",
      "",
      "2003..2005",
      "UPP8M v3*",
    ]) {
      const written = quote(value);
      expect(unquote(written), value).toBe(value);
      expect(parseQuery(`dsp:${written}`).node, value).toMatchObject({ t: "field", field: "dsp", values: [value] });
    }
    expect(quote("upp")).toBe("upp");
    expect(quote("S40 1st")).toBe('"S40 1st"');
    expect(quote("hw.rf")).toBe("hw.rf");
    // several values, quoted or not
    expect(parseQuery('names:a100,"A110i",x').node).toMatchObject({ values: ["a100", "A110i", "x"] });
  });

  it("matches whole, any case, `*` any run", () => {
    expect(matcher("UPP8M v3*")("upp8m V3.5")).toBe(true);
    expect(matcher("UPP8M v3*")("upp8m v2.2")).toBe(false);
    expect(matcher("*128*")("colour 128 x 128")).toBe(true);
    expect(matcher("a.b")("axb")).toBe(false);
    expect(matcher("S40 1st (96x65)")("s40 1st (96X65)")).toBe(true);
  });
});

describe("what the box offers", () => {
  const offer = (text: string, cursor = text.length) => completeQuery(text, cursor, catalogue, index.products);

  it("offers the fields' names while a name is typed, the short name first", () => {
    const c = offer("fam");
    expect(c).toMatchObject({ from: 0, to: 3 });
    expect(c?.options[0]).toEqual({ label: "family:", insert: "family:", detail: "Family" });
    expect(offer("gen")?.options[0]).toMatchObject({ insert: "gen:", detail: "Generation" });
    expect(offer("soc")?.options[0]).toMatchObject({ insert: "soc:", detail: "Main ASICs and application processors" });
    expect(offer("ha")?.options.map((o) => o.insert)).toContain("has:");
    expect(offer("family:upp -cat")).toMatchObject({ from: 12, to: 15 });
    expect(offer("family:upp -cat")?.options[0]?.insert).toBe("category:");
    expect(offer("")).toBeNull();
    expect(offer("family:upp ")).toBeNull();
    expect(offer('"quoted')).toBeNull();
    expect(offer("6610")).toBeNull();
  });

  it("offers a field's values after its colon, the commonest first, with how many rows hold each", () => {
    const c = offer("family:");
    expect(c).toMatchObject({ from: 7, to: 7 });
    expect(c?.options.map((o) => `${o.insert} ${o.detail}`)).toEqual([
      "upp 5",
      "rap 3",
      "mad 2",
      "tiku 1",
      "unknown 1",
    ]);
    expect(offer("family:t")?.options.map((o) => o.insert)).toEqual(["tiku"]);
    // a value with a space is written quoted; a label is shown beside an id
    expect(offer("ui:s40")?.options.map((o) => o.insert)).toEqual(['"S40 1st"', '"S40 2nd"']);
    expect(offer("rf:")?.options[0]).toEqual({ label: "rf-alpha — ALPHA618", insert: "rf-alpha", detail: "3" });
    expect(offer("rf:beta")?.options.map((o) => o.insert)).toEqual(["rf-beta"]);
    // only the last of several values is completed
    expect(offer("family:upp,ra")).toMatchObject({ from: 11, to: 13 });
    expect(offer("family:upp,ra")?.options.map((o) => o.insert)).toEqual(["rap"]);
    // nothing when the only value left is already written, or for a number or a date
    expect(offer("family:tiku")).toBeNull();
    expect(offer("builds:")).toBeNull();
    expect(offer("released:20")).toBeNull();
    expect(offer("flavour:")).toBeNull();
  });

  it("offers what `has:` may name: hardware kinds, fields, and the lists' own words", () => {
    const names = offer("has:")?.options.map((o) => o.insert) ?? [];
    expect(names.slice(0, 6)).toEqual(["photo", "firmware", "builds", "documents", "conflicts", "date"]);
    expect(offer("has:cam")?.options.map((o) => o.insert)).toEqual(["camera"]);
    expect(offer("-no:blu")?.options.map((o) => o.insert)).toEqual(["bluetooth"]);
    expect(offer("has:rel")?.options.map((o) => o.insert)).toEqual(["released", "released_year", "released_quarter"]);
  });

  it("completes at the cursor, not at the end", () => {
    expect(offer("fam category:terminal", 3)).toMatchObject({ from: 0, to: 3 });
    expect(offer("fam category:terminal", 3)?.options[0]?.insert).toBe("family:");
  });
});

describe("the inventory's list", () => {
  const hardware = hardwareCatalogue(index);
  const items = (query: string) => {
    const compiled = compileQuery(parseQuery(query), { catalogue: hardware });
    expect(compiled.issues, query).toEqual([]);
    return index.items.filter(compiled.test).map((i) => i.id);
  };

  it("takes the same language over its own fields", () => {
    expect(items("kind:rf")).toEqual(["rf-alpha", "rf-beta", "rf-mystery", "rf-cdma"]);
    expect(items("kind:rf has:part_numbers")).toEqual(["rf-alpha", "rf-beta"]);
    expect(items("has:processor")).toEqual(["cam-2mp", "bt-one"]);
    expect(items("program:on-chip")).toEqual(["bt-one"]);
    expect(items("product_count>=4")).toEqual(["zed8-v2", "core-a7", "dsp-l3", "pow-k", "disp-128", "disp-240"]);
    expect(items("products:ZA-3 kind:rf,pmic")).toEqual(["pow-e", "rf-beta"]);
    expect(items("generation:bb5 -generation:dct4")).toEqual(["rapx", "core-a9", "ret"]);
    expect(items("no:products")).toEqual([]);
    expect(items("9300001")).toEqual(["combo-128"]);
    expect(items("alpha")).toEqual(["rf-alpha"]);
  });
});

describe("the query without the term at the cursor", () => {
  it("is what the rest of the query filters by: a term's offers are counted over that", () => {
    expect(withoutTermAt("family:upp rf:", 14)).toBe("family:upp");
    expect(withoutTermAt("family:upp rf:alp has:camera", 17)).toBe("family:upp  has:camera");
    // a cursor inside a term removes the whole term
    expect(withoutTermAt("family:upp rf:helgo73a has:camera", 15)).toBe("family:upp  has:camera");
    expect(withoutTermAt("-category:terminal", 18)).toBe("");
    // a cursor in no term: the query unchanged
    expect(withoutTermAt("family:upp ", 11)).toBe("family:upp ");
    expect(withoutTermAt("", 0)).toBe("");
    // counted over the rows the rest lets through
    const rest = compileQuery(parseQuery(withoutTermAt("family:upp rf:", 14)), ctx);
    const rows = index.products.filter(rest.test);
    expect(completeQuery("family:upp rf:", 14, catalogue, rows)?.options.map((o) => `${o.insert} ${o.detail}`)).toEqual(
      ["rf-alpha 3", "rf-beta 2", "rf-cdma 1", "rf-mystery 1"],
    );
  });
});

describe("the views that come with the app", () => {
  it("are queries the lists can read: every field they name is one", () => {
    const hardware = hardwareCatalogue(index);
    expect(SHIPPED_VIEWS.length).toBeGreaterThan(5);
    for (const view of SHIPPED_VIEWS) {
      const cat = view.list === "products" ? catalogue : hardware;
      const state = readState(new URLSearchParams(view.query));
      expect(compileQuery(parseQuery(state.q), { catalogue: cat }).issues, view.name).toEqual([]);
      for (const field of [
        ...Object.keys(state.facets),
        ...Object.keys(state.ranges),
        ...state.group,
        ...state.sort.map((k) => k.field),
        ...(state.cols ?? []),
      ]) {
        expect(cat.get(field), `${view.name}: ${field}`).toBeDefined();
      }
      // a view's URL is what the app writes for its state
      expect(readState(new URLSearchParams(stateQuery(state))), view.name).toEqual(state);
    }
  });
});

describe("the filter language over schema 5", () => {
  it("names the specification's keys and readings: the line, the weight, the form, the cells known, the lineage", () => {
    expect(ids("line:A-series")).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
    expect(ids("weight<90")).toEqual(["ZA-3"]);
    expect(ids("form:fold")).toEqual(["ZB-10"]);
    expect(ids("has:price")).toEqual([]);
    expect(ids("has:lineage")).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
    expect(ids("predecessor:ZA-1")).toEqual(["ZA-3"]);
    expect(ids("spec_known:line -line:A-series")).toEqual([]);
    expect(ids("has:variants")).toEqual(["ZA-1", "ZA-2"]);
    expect(ids("account:variant")).toEqual(["ZA-2"]);
  });

  it("searches the account whole through its `same_as` once fetched (`about~word`)", () => {
    const cells = new Map([["about", catalog.cells("about") ?? {}]]);
    expect(ids('about~"four-way key"', { catalogue, cells })).toEqual(["ZA-1", "ZA-2"]);
    expect(compileQuery(parseQuery("about~torch"), ctx).wantCells).toEqual(["about"]);
  });

  it("gives the words a search over the prose looks for, and filters by the rest", () => {
    const { node } = parseQuery('"FM radio" about~music -text:torch family:upp spec.media~rds text:wallet');
    expect(needlesOf(node, catalogue)).toEqual([
      { text: "FM radio", within: null },
      { text: "music", within: "about" },
      { text: "rds", within: "spec.media" },
      { text: "wallet", within: null },
    ]);
    expect(needlesOf(null, catalogue)).toEqual([]);
    // free text set aside, negated words too: the rest of the query filters
    expect(ids("A100 family:upp", { catalogue, textAside: true })).toEqual(ids("family:upp"));
    expect(ids("-torch family:upp", { catalogue, textAside: true })).toEqual(ids("family:upp"));
    expect(withoutText(parseQuery("torch OR wallet").node)).toBeNull();
  });
});

describe("the query's terms, each taken off on its own", () => {
  const terms = (q: string) => queryTerms(q).map((t) => t.text);
  /** The query without each of its terms in turn. */
  const without = (q: string) => queryTerms(q).map((t) => withoutTerm(q, t));

  it("are the words, the field terms and the brackets side by side, each with its negation", () => {
    expect(terms("has:photo family:upp year>=2003")).toEqual(["has:photo", "family:upp", "year>=2003"]);
    expect(terms('6610 soc:"UPP8M v3*" -category:terminal')).toEqual(["6610", 'soc:"UPP8M v3*"', "-category:terminal"]);
    expect(terms("NOT has:camera (family:upp OR family:wd2) -(a b)")).toEqual([
      "NOT has:camera",
      "(family:upp OR family:wd2)",
      "-(a b)",
    ]);
    // an AND is not a term, nor is what parses to nothing
    expect(terms("has:photo AND family:upp")).toEqual(["has:photo", "family:upp"]);
    expect(terms("family: has:photo NOT")).toEqual(["has:photo"]);
    expect(terms("")).toEqual([]);
    expect(terms("   ")).toEqual([]);
  });

  it("are one where an OR outside brackets makes the whole query alternatives", () => {
    // `a b OR c` is `(a b) OR c`: neither side is required, so the query is one chip
    expect(terms("family:upp rf:a OR rf:b")).toEqual(["family:upp rf:a OR rf:b"]);
    expect(terms("rf:hlga618a | rf:helgo73a")).toEqual(["rf:hlga618a | rf:helgo73a"]);
  });

  it("read as the whole query reads them: each holds for what it holds for within it", () => {
    const q = "has:camera -category:car-phone family:upp";
    const each = queryTerms(q).map((t) => ids(t.text));
    expect(ALL.filter((id) => each.every((holds) => holds.includes(id)))).toEqual(ids(q));
  });

  it("come off leaving the rest as it was written, an AND with them", () => {
    expect(without("has:photo family:upp year>=2003")).toEqual([
      "family:upp year>=2003",
      "has:photo year>=2003",
      "has:photo family:upp",
    ]);
    // a quoted value keeps its spaces; a trailing space stays with the term before it
    expect(without('soc:"UPP8M  v3*" has:camera ')).toEqual(["has:camera ", 'soc:"UPP8M  v3*"']);
    expect(without("has:camera ")).toEqual([""]);
    expect(without("a AND b AND c")).toEqual(["b AND c", "a AND c", "a AND b"]);
    expect(without("(family:upp OR family:wd2) -category:terminal")).toEqual([
      "-category:terminal",
      "(family:upp OR family:wd2)",
    ]);
    expect(without("family:upp rf:a OR rf:b")).toEqual([""]);
  });
});
