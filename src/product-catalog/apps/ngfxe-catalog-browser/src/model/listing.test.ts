// SPDX-License-Identifier: MPL-2.0
// The list chain at the 25 addresses of `src/test/list-cases.json`, with no page: what each shows (its rows, groups,
// count, open facets and issues) as the page draws it from the same chain.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import { readCases } from "../../test/cases.ts";
import { FIXTURE, catalogOf } from "../../test/support.ts";
import { linesOf, rowsOfLines } from "./lines.ts";
import { countWords, deriveListing, listingNeeds } from "./listing.ts";
import { facetCounts, facetFields, facetShown, isActive } from "./list.ts";
import { lookupsOf } from "./lookups.ts";
import { parseRoute } from "./routes.ts";
import { layoutTimeline } from "./timeline.ts";
import type { CellColumn } from "./wire.ts";

interface Case {
  view: string | null;
  count: string | null;
  ids: string[];
  groups: string[];
  facets: Record<string, string[]>;
  issues: string[];
}

const catalog = await catalogOf(FIXTURE);
const lookups = lookupsOf(catalog.current.index);
const cases = readCases(join(dirname(fileURLToPath(import.meta.url)), "../test/list-cases.json")) as Record<
  string,
  Case
>;

/** How many values a facet lists before *Show all*; and the sentences' phones before *more*. */
const FACET_VALUES = 8;
const PHONES = 60;

/** The list at `url` as its page shows it. */
function shownAt(url: string): Case {
  const at = new URL(url, "http://localhost");
  const route = parseRoute({ path: at.pathname, search: at.search, hash: "" });
  if (route.page !== "products" && route.page !== "hardware") throw new Error(`${url}: no list`);
  const products = route.page === "products";
  const catalogue = products ? lookups.productCatalogue : lookups.hardwareCatalogue;
  const state = route.list;
  const needs = listingNeeds(state, state.q, catalogue, { rich: products, cards: null });
  const cells = new Map<string, CellColumn>();
  for (const id of needs.cells) {
    const column = catalog.cells(id);
    if (column !== null) cells.set(id, column);
  }
  const listing = deriveListing(products ? lookups.products : lookups.items, state, {
    list: products ? "products" : "hardware",
    catalogue,
    rich: products,
    cells,
    deep: needs.deep ? catalog.deepText() : {},
    hits: needs.search === null ? null : catalog.search(needs.search.needles, needs.search.parts),
  });
  const title = (field: string) => catalogue.get(field)?.title ?? field;
  let ids: string[];
  let groups: string[];
  if (listing.view === "timeline") {
    const axis = listing.options.axis?.id ?? "";
    const layout = layoutTimeline(listing.shown, listing.groups, axis, GEOMETRY, listing.byId);
    ids = layout?.lanes.flatMap((l) => l.items.map((p) => p.row.id)) ?? [];
    groups = listing.groups === null ? [] : (layout?.lanes.map((l) => `${l.key} ${l.label}${l.count}`) ?? []);
  } else if (listing.view === "search") {
    ids = listing.shown.slice(0, PHONES).map((r) => r.id);
    groups = [];
  } else {
    const lines = linesOf(listing.shown, listing.groups, new Set(), { members: listing.members });
    ids = rowsOfLines(lines).map((r) => r.id);
    groups = lines.flatMap((l) =>
      l.kind === "group" ? [`${l.group.path} ${title(l.group.field)}:${l.group.label}${l.group.count}`] : [],
    );
  }
  const facets: Record<string, string[]> = {};
  for (const def of facetFields(catalogue)) {
    if (def.facet !== "values") continue;
    const sel = state.facets[def.id];
    if (!catalogue.defaultFacets.includes(def.id) && !isActive(sel)) continue;
    const counts = facetCounts(listing.filtered, def, sel, { every: true });
    const pinned = new Set([...(sel?.include ?? []), ...(sel?.exclude ?? [])]);
    const values = facetShown(counts, pinned, FACET_VALUES).map((c) => `${c.value} ${c.count}`);
    if (values.length > 0) facets[def.id] = values;
  }
  const words = countWords(
    listing.counts,
    products ? ["product type", "product types"] : ["inventory item", "inventory items"],
  );
  return {
    view: listing.view,
    count: words.models === null ? words.types : `${words.types} · ${words.models}`,
    ids,
    groups,
    facets,
    issues: listing.issues.map((i) => i.message),
  };
}

/** Any card size: the lanes and the order of their cards do not depend on it. */
const GEOMETRY = { cardW: 180, cardH: 96, row: 106, lanePad: 10, left: 148, head: 30, perYear: 130 };

describe("the list chain", () => {
  it("covers the page's 25 addresses", () => {
    expect(Object.keys(cases)).toHaveLength(25);
  });

  it.each(Object.keys(cases))("%s", (url) => {
    const pinned = cases[url];
    if (pinned === undefined) throw new Error(`no case for ${url}`);
    const { view, count, ids, groups, facets, issues } = pinned;
    expect(shownAt(url)).toEqual({ view, count, ids, groups, facets, issues });
  });
});
