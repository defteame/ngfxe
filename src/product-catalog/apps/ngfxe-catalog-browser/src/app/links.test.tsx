// SPDX-License-Identifier: MPL-2.0
// Every page's links lead to a page: each `a[href]` in the page's own space parses to a route, never the missing one.
import { act } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { parseRoute } from "../model/routes.ts";
import { PRODUCT_TABS } from "../model/tabs.ts";
import { FIXTURE, catalogOf } from "../../test/support.ts";
import { forgetKept, renderAt } from "../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

/** The server's own paths: pictures, files, the API. */
const SERVER = new Set(["photo", "file", "original", "api"]);

const PAGES = [
  "/",
  "/products?view=table",
  "/products?view=table&open=ZA-1",
  "/products?view=gallery",
  "/products?view=timeline",
  ...PRODUCT_TABS.map((tab) => `/products/ZA-2?tab=${tab}`),
  "/products/ZA-1/family",
  "/hardware",
  "/hardware?part=kinds",
  "/hardware?part=families",
  "/hardware/rf-alpha",
  "/compare?ids=ZA-1,ZA-2",
  "/compare?ids=ZA-1,ZA-2&part=hardware",
  "/problems",
  "/sources",
];

describe("every link", () => {
  it.each(PAGES)("on %s leads to a page", async (page) => {
    renderAt(page, catalog);
    // the reads the page makes, answered
    await act(() => new Promise((r) => setTimeout(r, 30)));
    const hrefs = [...document.querySelectorAll("a[href]")].map((a) => a.getAttribute("href") ?? "");
    const pages = hrefs.filter((h) => {
      if (!h.startsWith("/")) return false;
      const url = new URL(h, "http://localhost");
      const root = url.pathname.split("/")[1] ?? "";
      return !SERVER.has(root) && !/\.[a-z]+$/i.test(url.pathname);
    });
    expect(pages.length).toBeGreaterThan(0);
    const missing = pages.filter((h) => {
      const url = new URL(h, "http://localhost");
      return parseRoute({ path: url.pathname, search: url.search, hash: url.hash }).page === "missing";
    });
    expect(missing).toEqual([]);
  });
});
