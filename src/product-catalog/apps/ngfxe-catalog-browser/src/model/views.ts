// SPDX-License-Identifier: MPL-2.0
// The views shipped with the app. Each is a name and a list state as a URL query (`model/url.ts`), so a view is just
// a link. They are example questions ("which phones share the 6610i's chips and have firmware?") written against the
// catalog's ids; on a catalog that lacks an id they name, the list comes up empty or the query box flags the unknown
// field. A person's own views are kept in the browser (`src/store/prefs.ts`).
//
// **Opening view**: a list's bare URL opens the view the person chose for it (kept in the browser), else the app's:
// *DCT-4, year by year* for product types (the Filters menu's Generation: DCT-4, every type with or without a
// picture), the table for the inventory. A URL with any parameter is shown as it says. Where the bare URL opens another
// view, a list with nothing chosen links to `view=table`, so that link still leads to itself.

export interface SavedView {
  name: string;
  /** The question it answers, shown on the menu's second line. */
  about: string;
  list: "products" | "hardware";
  /** The list's state as the text after `?`. */
  query: string;
}

export const SHIPPED_VIEWS: readonly SavedView[] = [
  {
    name: "Every product type, a table",
    about: "the catalog's order, a model's types one row: the list with nothing chosen",
    list: "products",
    query: "view=table",
  },
  {
    name: "The 6610i's relatives with firmware", // not-a-model-name: a view of one phone's relatives
    about:
      "the 6610i's main chip, power chip and a radio chip of its line, with builds read — the nearest by shared hardware first", // not-a-model-name: the same view's phone
    list: "products",
    query:
      "q=soc:upp8m-v2 hw.pmic:uemk rf:hlga618a,helgo73a has:firmware&ref=RM-37&sort=-similarity&cols=designator,model,similarity,shared,main_asic,pmic,hw.rf,hw.display,year,builds", // not-a-model-name: the same view's phone
  },
  {
    name: "Phones with no photo",
    about: "the phones still to be pictured, by generation",
    list: "products",
    query: "q=category:phone -has:photo&group=generation&sort=model",
  },
  {
    name: "DCT-4, year by year",
    about:
      "every DCT-4 product type, as a gallery by year, each by its date: the release (else the announcement, else the first build)",
    list: "products",
    query: "f.generation=dct4&view=gallery&group=year",
  },
  {
    name: "The photos, year by year",
    about:
      "every product type that shows a picture, as a gallery by year, each by its date: the release (else the announcement, else the first build)",
    list: "products",
    query: "q=has:photo&view=gallery&group=year",
  },
  {
    name: "BB5 on RAPIDO",
    about: "the BB5 product types whose main ASIC is a RAPIDO die, by die",
    list: "products",
    query: "q=gen:bb5 main_asic:RAPIDO*&group=main_asic&sort=year",
  },
  {
    name: "Two processors",
    about: "the boards with an application processor or a second DSP beside the cellular node",
    list: "products",
    // `%2B` is a plus sign: a bare `+` in a URL's query is a space
    query: "q=arrangement~%2B&group=arrangement&cols=designator,model,generation,nodes,main_asic,ui,year",
  },
  {
    name: "Along the years, by family",
    about: "the timeline, a lane per family",
    list: "products",
    query: "view=timeline&group=family",
  },
  {
    name: "Along the years, a lane per line",
    about:
      "the timeline by announcement, a lane per Nokia line, a model's types one card, the lineage drawn (the line and the lineage are the specification's, unknown until written)",
    list: "products",
    query: "view=timeline&group=line&axis=announced&details.timeline=compact",
  },
  {
    name: "The phones as sold",
    about: "the gallery's Specification cards, the lightest first, those whose specification is written",
    list: "products",
    query: "q=has:spec&view=gallery&sort=weight_g&details.gallery=spec",
  },
  {
    name: "The most carried parts",
    about: "the inventory by how many product types carry each item",
    list: "hardware",
    query: "sort=-product_count&cols=id,name,kind,product_count,generations,families",
  },
  {
    name: "Parts with a processor of their own",
    about: "where each one's program comes from",
    list: "hardware",
    query: "q=has:processor&group=processor_program&cols=id,name,kind,processor_isa,processor_program,product_count",
  },
];

/** The view the product types' list opens in by default. */
export const OPENING_VIEW = "DCT-4, year by year";

/** The query for a list's plain table, used where the bare URL opens another view. */
export const TABLE_QUERY = "view=table";

/** The query of the app's opening view for a list; null where the bare URL is the table. */
export function shippedOpening(list: "products" | "hardware"): string | null {
  return SHIPPED_VIEWS.find((v) => v.list === list && v.name === OPENING_VIEW)?.query ?? null;
}

/** The query a list's bare URL opens: the person's choice (`own`: a view's query, or empty for the table), else the
 *  app's; null where the bare URL is the table. */
export function defaultOpening(list: "products" | "hardware", own: string | null): string | null {
  if (typeof own === "string")
    return own === "" || own === TABLE_QUERY ? (shippedOpening(list) === null ? null : TABLE_QUERY) : own;
  return shippedOpening(list);
}

/** The opening query when the URL has no parameter (`search` is the text after `?`); null when it has any. */
export function openingQuery(search: string, list: "products" | "hardware", own: string | null): string | null {
  if ([...new URLSearchParams(search).keys()].length > 0) return null;
  return defaultOpening(list, own);
}

/** A list's URL for a state's query. An empty query gives the bare path, or the table's query when the bare path
 *  opens another view (`opens`). */
export function listHref(base: string, query: string, opens: boolean): string {
  if (query !== "") return `${base}?${query}`;
  return opens ? `${base}?${TABLE_QUERY}` : base;
}
