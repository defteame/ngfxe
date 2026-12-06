// SPDX-License-Identifier: MPL-2.0
// The opening view: a bare URL opens the person's choice, else the app's (the photos year by year for product types);
// a URL with any parameter wins.
import { describe, expect, it } from "vitest";

import { SHIPPED_VIEWS, TABLE_QUERY, defaultOpening, listHref, openingQuery, shippedOpening } from "./views.ts";

const PHOTOS = "q=has:photo&view=gallery&group=year";

describe("the view a list opens in", () => {
  it("is the photos, year by year, for the product types, and the table for the inventory", () => {
    expect(SHIPPED_VIEWS.find((v) => v.name === "The photos, year by year")?.query).toBe(PHOTOS);
    expect(shippedOpening("products")).toBe(PHOTOS);
    expect(shippedOpening("hardware")).toBeNull();
    expect(openingQuery("", "products", null)).toBe(PHOTOS);
    expect(openingQuery("", "hardware", null)).toBeNull();
  });

  it("gives way to an address that says anything: a view, a filter, an order, the panel", () => {
    for (const search of ["view=table", "view=timeline", "f.family=upp", "q=has:camera", "sort=year", "open=ZA-1"])
      expect(openingQuery(search, "products", null), search).toBeNull();
    // also when the person has chosen a view
    expect(openingQuery("f.family=upp", "products", "view=timeline&group=family")).toBeNull();
  });

  it("gives way to the person's own choice, kept in the browser: a view's query, the empty one the table", () => {
    expect(openingQuery("", "products", "view=timeline&group=family")).toBe("view=timeline&group=family");
    expect(openingQuery("", "products", "")).toBe(TABLE_QUERY);
    expect(openingQuery("", "products", TABLE_QUERY)).toBe(TABLE_QUERY);
    // the inventory's table is its bare URL, so choosing it needs no query
    expect(openingQuery("", "hardware", "")).toBeNull();
    expect(openingQuery("", "hardware", "f.status=unknown")).toBe("f.status=unknown");
    expect(defaultOpening("hardware", null)).toBeNull();
    expect(defaultOpening("products", null)).toBe(PHOTOS);
  });

  it("makes the list with nothing chosen say the table where the bare address opens another view", () => {
    expect(listHref("/products", "", true)).toBe("/products?view=table");
    expect(listHref("/hardware", "", false)).toBe("/hardware");
    expect(listHref("/products", "f.family=upp", true)).toBe("/products?f.family=upp");
  });
});
