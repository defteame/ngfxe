// SPDX-License-Identifier: MPL-2.0
// A list's state through its URL query and back: each key alone, every key at once, and the characters left unescaped.
import { describe, expect, it } from "vitest";

import { customDetails, presetDetails } from "./details.ts";
import { type ListState, emptyState } from "./list.ts";
import { readState, stateQuery } from "./url.ts";

const state = (part: Partial<ListState>): ListState => ({ ...emptyState(), ...part });
const back = (query: string): ListState => readState(new URLSearchParams(query));

/** Each key of the state alone, and the query it writes. */
const KEYS: [string, Partial<ListState>, string][] = [
  ["q", { q: "family:upp has:camera" }, "q=family:upp+has:camera"],
  ["deep", { deep: true }, "deep=1"],
  ["facets", { facets: { family: { include: ["upp", "rap"], exclude: [] } } }, "f.family=upp&f.family=rap"],
  ["facets, none", { facets: { family: { include: [""], exclude: [] } } }, "f.family="],
  ["not-facets", { facets: { category: { include: [], exclude: ["car-phone"] } } }, "x.category=car-phone"],
  [
    "facets and not-facets",
    { facets: { "hw.pmic": { include: ["ret"], exclude: ["pow-e"] }, family: { include: ["upp"], exclude: [] } } },
    "f.family=upp&f.hw.pmic=ret&x.hw.pmic=pow-e",
  ],
  ["ranges", { ranges: { year: { min: "2003", max: "2005" } } }, "r.year=2003..2005"],
  ["ranges, open below", { ranges: { year: { min: null, max: "2006" } } }, "r.year=..2006"],
  ["ranges, open above", { ranges: { released: { min: "2003-Q2", max: null } } }, "r.released=2003-Q2.."],
  [
    "sort",
    {
      sort: [
        { field: "year", desc: true },
        { field: "designator", desc: false },
      ],
    },
    "sort=-year,designator",
  ],
  ["group", { group: ["family", "generation"] }, "group=family,generation"],
  ["cols", { cols: ["designator", "model", "parts.display"] }, "cols=designator,model,parts.display"],
  ["cols, none", { cols: [] }, "cols="],
  ["view", { view: "gallery" }, "view=gallery"],
  ["view, timeline", { view: "timeline" }, "view=timeline"],
  ["view, search", { view: "search" }, "view=search"],
  ["thumb", { thumb: "xl" }, "thumb=xl"],
  ["pictures", { pictures: true }, "pictures=1"],
  ["open", { open: "ZA-1" }, "open=ZA-1"],
  ["details, a preset", { details: { gallery: presetDetails("compact"), timeline: null } }, "details.gallery=compact"],
  [
    "details, fields",
    { details: { gallery: null, timeline: customDetails(["model", "designator", "parts.camera"]) } },
    "details.timeline=model,designator,parts.camera",
  ],
  ["ref", { ref: "ZA-1" }, "ref=ZA-1"],
  ["axis", { axis: "announced" }, "axis=announced"],
  ["variants", { variants: "apart" }, "variants=apart"],
  ["lineage", { lineage: false }, "lineage=0"],
  ["within", { within: ["account", "facts"] }, "in=account,facts"],
];

describe("a list's state in its URL", () => {
  it("is empty for the default state", () => {
    expect(stateQuery(emptyState())).toBe("");
    expect(back("")).toEqual(emptyState());
  });

  it.each(KEYS)("%s: written, and read back", (_, part, query) => {
    const s = state(part);
    expect(stateQuery(s)).toBe(query);
    expect(back(query)).toEqual(s);
  });

  it("writes every key at once in a fixed order, and reads them back", () => {
    const s: ListState = {
      q: "family:upp has:camera",
      deep: true,
      facets: { family: { include: ["upp"], exclude: [] }, "hw.pmic": { include: ["ret"], exclude: ["pow-e"] } },
      ranges: { year: { min: "2003", max: "2005" }, released: { min: "2003-Q2", max: null } },
      sort: [
        { field: "year", desc: true },
        { field: "designator", desc: false },
      ],
      group: ["family", "generation"],
      cols: ["designator", "model"],
      view: "gallery",
      thumb: "xl",
      pictures: true,
      open: "ZA-1",
      tab: "photos",
      details: { gallery: presetDetails("compact"), timeline: customDetails(["model", "designator"]) },
      ref: "ZA-2",
      axis: "announced",
      variants: "apart",
      lineage: false,
      within: ["account", "facts"],
    };
    const query = stateQuery(s);
    expect(query).toBe(
      "q=family:upp+has:camera&deep=1&f.family=upp&f.hw.pmic=ret&x.hw.pmic=pow-e&r.released=2003-Q2..&r.year=2003..2005" +
        "&sort=-year,designator&group=family,generation&cols=designator,model&view=gallery&thumb=xl&pictures=1" +
        "&details.gallery=compact&details.timeline=model,designator&ref=ZA-2&axis=announced&variants=apart&lineage=0" +
        "&in=account,facts&open=ZA-1&tab=photos",
    );
    expect(back(query)).toEqual(s);
  });

  it("leaves colons, commas and slashes unescaped, and escapes the rest", () => {
    const s = state({
      q: 'soc:"UPP8M v3*" a/b,c & d=e #f',
      facets: { "hw.soc": { include: ["upp8m:v3/a,b"], exclude: [] } },
    });
    const query = stateQuery(s);
    expect(query).toBe("q=soc:%22UPP8M+v3*%22+a/b,c+%26+d%3De+%23f&f.hw.soc=upp8m:v3/a,b");
    expect(query).not.toMatch(/%3A|%2C|%2F/i);
    expect(back(query)).toEqual(s);
    // an address written with the escapes reads the same
    expect(back("q=soc%3A%22UPP8M+v3*%22+a%2Fb%2Cc+%26+d%3De+%23f&f.hw.soc=upp8m%3Av3%2Fa%2Cb")).toEqual(s);
  });

  it("reads an unknown or unreadable value as the default", () => {
    expect(back("view=list&thumb=huge&variants=maybe&lineage=yes&in=nothing&r.year=2003&sort=,&group=a,b,c")).toEqual(
      state({ group: ["a", "b"] }),
    );
  });
});
