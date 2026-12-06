// SPDX-License-Identifier: MPL-2.0
// Tests the routes: every page's address parses back to the route it was made from, a bare list address opens the
// kept opening view, and the server's page roots cover every page.
import { describe, expect, it } from "vitest";

import { COMPARE_MAX } from "./compare.ts";
import { NONE, emptyState } from "./list.ts";
import { PAGE_ROOTS, type Route, href, parseRoute } from "./routes.ts";
import { readState } from "./url.ts";
import { TABLE_QUERY, shippedOpening } from "./views.ts";

/** An address's route, as the browser gives its parts. */
function routeOf(address: string, opening = {}): Route {
  const url = new URL(address, "http://localhost");
  return parseRoute({ path: url.pathname, search: url.search, hash: url.hash }, opening);
}

const list = (query: string) => readState(new URLSearchParams(query));

describe("an address made by href", () => {
  it.each<[string, Route]>([
    [href.overview(), { page: "overview" }],
    [href.products({ view: "table" }, true), { page: "products", list: list("view=table"), opens: true }],
    [
      href.products({ ...list("f.family=upp&sort=-year"), open: "ZA-1", tab: "hardware" }),
      { page: "products", list: { ...list("f.family=upp&sort=-year"), open: "ZA-1", tab: "hardware" }, opens: true },
    ],
    [href.product("ZA-1"), { page: "product", id: "ZA-1", tab: "facts", anchor: null }],
    [href.product("ZA-1", "sources", "source-2"), { page: "product", id: "ZA-1", tab: "sources", anchor: "source-2" }],
    [href.product("a/b c"), { page: "product", id: "a/b c", tab: "facts", anchor: null }],
    [href.family("ZA-1"), { page: "family", id: "ZA-1" }],
    [href.hardware("kinds"), { page: "hardware", part: "kinds", list: emptyState(), opens: false }],
    [href.hardware("families"), { page: "hardware", part: "families", list: emptyState(), opens: false }],
    [
      href.hardware("items", list("q=kind:rf")),
      { page: "hardware", part: "items", list: list("q=kind:rf"), opens: false },
    ],
    [href.item("rf-alpha"), { page: "item", id: "rf-alpha", open: null, tab: "facts" }],
    [
      href.item("rf-alpha", { open: "ZA-1", tab: "builds" }),
      { page: "item", id: "rf-alpha", open: "ZA-1", tab: "builds" },
    ],
    [href.compare(), { page: "compare", ids: null, part: "spec", open: null, tab: "facts" }],
    [
      href.compare(["ZA-1", "ZA-2"], "hardware", { open: "ZA-2" }),
      { page: "compare", ids: ["ZA-1", "ZA-2"], part: "hardware", open: "ZA-2", tab: "facts" },
    ],
    [href.problems(), { page: "problems" }],
    [href.sources(), { page: "sources", anchor: null }],
    [href.sources("census:dct4"), { page: "sources", anchor: "census:dct4" }],
  ])("%s parses back to its route", (address, route) => {
    expect(routeOf(address)).toEqual(route);
  });

  it("a facet's link is the list filtered by that value, with what else is asked", () => {
    expect(href.facet("products", "family", "upp")).toBe("/products?f.family=upp");
    expect(href.facet("products", "hw.rf", "rf-alpha", { view: "gallery" })).toBe(
      "/products?f.hw.rf=rf-alpha&view=gallery",
    );
    expect(href.facet("products", "ui", NONE)).toBe("/products?f.ui=");
    expect(href.facet("hardware", "kind", "rf")).toBe("/hardware?f.kind=rf");
    const parsed = routeOf(href.facet("products", "ui", NONE));
    expect(parsed.page === "products" && parsed.list.facets.ui).toEqual({ include: [NONE], exclude: [] });
  });

  it("the likeness ranks every product type by what it shares with one", () => {
    const parsed = routeOf(href.likeness("ZA-1"));
    expect(parsed.page).toBe("products");
    if (parsed.page !== "products") return;
    expect(parsed.list.ref).toBe("ZA-1");
    expect(parsed.list.sort).toEqual([{ field: "similarity", desc: true }]);
    expect(parsed.list.cols?.slice(0, 3)).toEqual(["designator", "model", "similarity"]);
  });

  it("a picture's, an original's and a file's address", () => {
    expect(href.picture("dct4/a100-za1/lead.webp", "abc")).toBe("/photo/dct4/a100-za1/lead.webp?v=abc");
    expect(href.original("dct4/a100-za1", "lead-original.jpg")).toBe("/original/dct4/a100-za1/lead-original.jpg");
    expect(href.file("dct4/a100-za1/facts.yaml")).toBe("/file/dct4/a100-za1/facts.yaml");
  });
});

describe("a list's bare address", () => {
  it("opens the person's opening view, else the app's, without changing the address", () => {
    const shipped = shippedOpening("products") ?? "";
    expect(routeOf("/products")).toEqual({ page: "products", list: list(shipped), opens: true });
    expect(routeOf("/products", { products: "view=timeline" })).toEqual({
      page: "products",
      list: list("view=timeline"),
      opens: true,
    });
    // the person chose the table
    expect(routeOf("/products", { products: "" })).toEqual({ page: "products", list: list(TABLE_QUERY), opens: true });
    // an address that says anything is shown as it says
    expect(routeOf("/products?view=table", { products: "view=timeline" })).toMatchObject({ list: list("view=table") });
    // the inventory opens in its table
    expect(routeOf("/hardware")).toEqual({ page: "hardware", part: "items", list: emptyState(), opens: false });
  });

  it("an empty state links to the table where the bare address opens another view", () => {
    expect(href.products({}, true)).toBe(`/products?${TABLE_QUERY}`);
    expect(href.products({}, false)).toBe("/products");
  });
});

describe("the side panel's product type", () => {
  it("is read once, as the list's own, with its tab", () => {
    const parsed = routeOf("/products?view=gallery&open=ZA-1&tab=photos");
    expect(parsed).toMatchObject({ list: { view: "gallery", open: "ZA-1", tab: "photos" } });
    expect(href.products(parsed.page === "products" ? parsed.list : {})).toBe(
      "/products?view=gallery&open=ZA-1&tab=photos",
    );
    // a tab with no product type open is not written
    expect(href.products({ tab: "photos" })).toBe("/products");
  });

  it("an unknown tab is Facts", () => {
    expect(routeOf("/products/ZA-1?tab=nothing")).toMatchObject({ tab: "facts" });
    expect(routeOf("/compare?open=ZA-1&tab=nothing")).toMatchObject({ open: "ZA-1", tab: "facts" });
    expect(routeOf("/products?open=ZA-1&tab=nothing")).toMatchObject({ list: { open: "ZA-1", tab: "facts" } });
  });
});

describe("the compare's names", () => {
  it("are each read once, at most five", () => {
    expect(routeOf("/compare?ids=A,B,A,,C")).toMatchObject({ ids: ["A", "B", "C"] });
    expect(routeOf("/compare?ids=A,B,C,D,E,F")).toMatchObject({ ids: ["A", "B", "C", "D", "E"].slice(0, COMPARE_MAX) });
    expect(routeOf("/compare?part=hardware")).toMatchObject({ ids: null, part: "hardware" });
    expect(routeOf("/compare?ids=")).toMatchObject({ ids: [] });
    expect(href.compare([])).toBe("/compare");
  });
});

describe("an address no page is at", () => {
  it.each([
    "/nowhere",
    "/products/ZA-1/family/more",
    "/products/ZA-1/photos",
    "/problems/ZA-1",
    "/compare/ZA-1",
    "/sources/x",
    "/hardware/rf-alpha/more",
  ])("%s is missing", (address) => {
    expect(routeOf(address)).toEqual({ page: "missing" });
  });
});

describe("the page's roots", () => {
  it("cover every page's address", () => {
    const addresses = [
      href.overview(),
      href.products(),
      href.product("ZA-1"),
      href.family("ZA-1"),
      href.hardware(),
      href.item("x"),
      href.compare(),
      href.problems(),
      href.sources(),
    ];
    for (const a of addresses) expect(PAGE_ROOTS).toContain(new URL(a, "http://localhost").pathname.split("/")[1]);
    expect(routeOf(`/${PAGE_ROOTS.find((r) => r === "") ?? "x"}`).page).toBe("overview");
  });
});
