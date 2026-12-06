// SPDX-License-Identifier: MPL-2.0
// Tests that each kind of page says a read that failed, with Try again, and that Try again reads it again; that the
// page waits for what a query needs, in words, and stops waiting when it fails; the start and its Try again; and the
// status bar's word for the event stream.
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { DESKTOP_LAYOUT, LayoutProvider } from "@ngfxe/ui-kit/layout";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { TEXT_KEY, type Key, carriersKey, cellsKey, productKey, searchKey } from "../model/keys.ts";
import { DEFAULT_PARTS } from "../model/search.ts";
import { createCatalog } from "../store/catalog.ts";
import { fakeApi } from "../test/fakeApi.ts";
import { forgetKept, renderAt } from "../test/render.tsx";
import { App } from "./App.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

/** The app at `path`, each of `failing` answered with a failure. */
function failingAt(path: string, ...failing: Key[]) {
  const api = fakeApi(catalog);
  for (const key of failing) api.failing.add(key);
  return renderAt(path, catalog, undefined, api);
}

/** The alert that names `words`. */
const alertWith = (words: RegExp) =>
  waitFor(() => {
    const alert = screen.getAllByRole("alert").find((a) => words.test(a.textContent));
    if (alert === undefined) throw new Error(`no alert says ${words}`);
    return alert;
  });

describe("a read that fails", () => {
  it("a list's cell column: said above the list; Try again fills the column", async () => {
    const user = userEvent.setup();
    const key = cellsKey("parts.display");
    const { api } = failingAt("/products?cols=designator,parts.display&variants=apart", key);
    const alert = await alertWith(/Display could not be read: the server answered 500/);
    // the column's cells are blank, not on their way
    expect(document.querySelector("[data-row='ZA-1']")?.textContent).not.toContain("…");
    api.failing.delete(key);
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(document.querySelector("[data-row='ZA-1']")?.textContent).toContain("130x130 passive-matrix colour"),
    );
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a query's cell: the list waits in words, then says it failed in its place", async () => {
    const api = fakeApi(catalog);
    let fail: (e: Error) => void = () => undefined;
    const get = api.get;
    // the column's answer waits until the test fails it
    api.get = (key) =>
      key === cellsKey("parts.display")
        ? new Promise((_, reject) => {
            fail = reject;
          })
        : get(key);
    renderAt("/products?q=parts.display~130x130", catalog, undefined, api);
    expect(screen.getByTestId("query-waits").textContent.trim()).toBe("Reading Display…");
    expect(screen.getByTestId("query-waits").querySelector("[data-slot=empty][data-variant=row]")).not.toBeNull();
    fail(new Error("the server answered 500"));
    const alert = await alertWith(/Display could not be read/);
    expect(screen.getByTestId("query-waits").contains(alert)).toBe(true);
    expect(screen.queryByText("Reading Display…")).toBeNull();
  });

  it("a query's cell in the sentences: said in their place, not waited for; Try again finds them", async () => {
    const user = userEvent.setup();
    const key = cellsKey("parts.display");
    const { api } = failingAt(`/products?view=search&q=${encodeURIComponent("parts.display~130x130 bar")}`, key);
    const alert = await alertWith(/Display could not be read: the server answered 500/);
    expect(screen.getByTestId("search").contains(alert)).toBe(true);
    expect(screen.queryByText("Looking for the words…")).toBeNull();
    expect(screen.queryByTestId("search-count")).toBeNull();
    api.failing.delete(key);
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(document.querySelectorAll("[data-hits]").length).toBeGreaterThan(0));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByTestId("query-waits")).toBeNull();
  });

  it("the statements' text for a deep search", async () => {
    failingAt("/products?q=text:torch", TEXT_KEY);
    const alert = await alertWith(/The statements and notes could not be read/);
    expect(screen.getByTestId("query-waits").contains(alert)).toBe(true);
  });

  it("the sentences' search", async () => {
    failingAt("/products?view=search&q=radio", searchKey([{ text: "radio", within: null }], DEFAULT_PARTS));
    const alert = await alertWith(/The search could not be made/);
    expect(screen.getByTestId("search").contains(alert)).toBe(true);
  });
});

describe("a page's read that fails", () => {
  it("a product type's: said in its tabs; Try again shows its facts", async () => {
    const user = userEvent.setup();
    const { api } = failingAt("/products/ZA-1", productKey("ZA-1"));
    const alert = await alertWith(/ZA-1 could not be read/);
    api.failing.delete(productKey("ZA-1"));
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(document.querySelectorAll("[data-cell]").length).toBeGreaterThan(10));
  });

  it("the model a variant shows", async () => {
    failingAt("/products/ZA-2", productKey("ZA-1"));
    await alertWith(/ZA-1, whose sections and pictures this type shows, could not be read/);
  });

  it("a family's type, on its card", async () => {
    failingAt("/products/ZA-1/family", productKey("ZA-2"));
    const alert = await alertWith(/ZA-2 could not be read/);
    expect(alert.closest("[data-type]")?.getAttribute("data-type")).toBe("ZA-2");
  });

  it("a compared type's, in its column", async () => {
    failingAt("/compare?ids=ZA-1,ZA-3", productKey("ZA-3"));
    const alert = await alertWith(/ZA-3 could not be read/);
    expect(alert.closest("th")?.getAttribute("data-compare")).toBe("ZA-3");
  });

  it("the model a compared variant shows, in the variant's column; Try again fills it", async () => {
    const user = userEvent.setup();
    const { api } = failingAt("/compare?ids=ZA-2,ZA-3", productKey("ZA-1"));
    const alert = await alertWith(/ZA-1, whose sections ZA-2 shows, could not be read: the server answered 500/);
    expect(alert.closest("th")?.getAttribute("data-compare")).toBe("ZA-2");
    api.failing.delete(productKey("ZA-1"));
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("an item's carriers", async () => {
    failingAt("/hardware/bt-one", carriersKey("bt-one"));
    await alertWith(/What places each product type could not be read/);
  });
});

describe("the reads a page makes", () => {
  it("the compare reads each compared type once", async () => {
    const { api } = renderAt("/compare?ids=ZA-1,ZA-3,ZB-10,ZC-5,ZD-7", catalog);
    await waitFor(() => expect(document.querySelectorAll("[data-spec]").length).toBeGreaterThan(3));
    const products = api.asked.filter((k) => k.startsWith("product/"));
    expect(new Set(products)).toEqual(new Set(["ZA-1", "ZA-3", "ZB-10", "ZC-5", "ZD-7"].map(productKey)));
    expect(products.length).toBe(new Set(products).size);
  });

  it("a deep search waits for the statements, then filters", async () => {
    const { api } = renderAt("/products?q=text:torch", catalog);
    await waitFor(() => expect(api.asked).toContain(TEXT_KEY));
    await waitFor(() => expect(screen.queryByTestId("query-waits")).toBeNull());
  });

  it("the inventory's `text:` searches its names: there are no statements to wait for", () => {
    const { api } = renderAt("/hardware?q=text:alpha", catalog);
    expect(screen.queryByTestId("query-waits")).toBeNull();
    expect(screen.getByTestId("count").textContent).toMatch(/^[1-9]\d* of 24 inventory items$/);
    expect(api.asked).not.toContain(TEXT_KEY);
  });
});

describe("the start", () => {
  it("Try again after a failed start shows the start again, then what failed this time", async () => {
    const user = userEvent.setup();
    const api = fakeApi(catalog);
    const fails: ((e: Error) => void)[] = [];
    api.index = () =>
      new Promise((_, reject) => {
        fails.push(reject);
      });
    window.history.replaceState(null, "", "/products");
    render(
      <LayoutProvider layout={DESKTOP_LAYOUT}>
        <App catalog={createCatalog(api)} />
      </LayoutProvider>,
    );
    expect(screen.getByTestId("starting")).toBeDefined();
    fails[0]?.(new Error("Failed to fetch"));
    const failed = await screen.findByTestId("start-failed");
    // plain words in sight; the browser's own error and the server's command under Details, on demand
    expect(screen.getByText("The catalog did not load")).toBeDefined();
    expect(screen.getByText("Its server did not answer. Try again in a moment.")).toBeDefined();
    expect(screen.getByTestId("start-details").tagName).toBe("DETAILS");
    expect(screen.getByTestId("start-details").hasAttribute("open")).toBe(false);
    expect(failed.textContent).toContain("Failed to fetch");
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(fails).toHaveLength(2);
    expect(screen.getByTestId("starting")).toBeDefined();
    expect(screen.queryByTestId("start-failed")).toBeNull();
    fails[1]?.(new Error("the server answered 503"));
    expect((await screen.findByTestId("start-failed")).textContent).toContain("the server answered 503");
  });
});

describe("the status bar's word for the event stream", () => {
  const word = () => screen.queryByTestId("not-connected");

  it("says nothing while live or connecting, and Not connected from the stream going down until its next hello", () => {
    const { api, store } = renderAt("/products", catalog);
    const reading = store.getState().reading?.id ?? "";
    expect(word()).toBeNull();
    act(() => api.emit({ kind: "hello", reading }));
    expect(word()).toBeNull();
    act(() => api.emit({ kind: "down" }));
    expect(word()?.textContent).toBe("Not connected");
    expect(word()?.querySelector<HTMLElement>("[data-slot=status-dot]")?.dataset.tone).toBe("warn");
    act(() => api.emit({ kind: "connecting" }));
    expect(word()?.textContent).toBe("Not connected");
    act(() => api.emit({ kind: "hello", reading }));
    expect(word()).toBeNull();
  });
});
