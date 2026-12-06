// SPDX-License-Identifier: MPL-2.0
// The page's keys: `g` then a letter goes to a page, `/` to the search, Escape closes the side panel, and none of
// them acts while a field has the keyboard or a menu is open; the palette lists every page with its keys.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { forgetKept, renderAt } from "../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

const title = () => document.querySelector("main [data-page-title]")?.textContent;

describe("g then a letter", () => {
  it.each([
    ["o", "/", "Overview"],
    ["p", "/products", "Products"],
    ["h", "/hardware", "Hardware"],
    ["c", "/compare", "Compare"],
    ["s", "/sources", "Sources"],
    ["!", "/problems", "Problems"],
  ])("g %s goes to %s", async (letter, path, page) => {
    const user = userEvent.setup();
    renderAt(letter === "s" ? "/problems" : "/sources", catalog);
    await user.keyboard(`g${letter}`);
    await waitFor(() => expect(title()).toBe(page));
    expect(window.location.pathname).toBe(path);
  });

  it("a letter alone, or long after g, goes nowhere", async () => {
    const user = userEvent.setup();
    renderAt("/sources", catalog);
    await user.keyboard("h");
    expect(window.location.pathname).toBe("/sources");
    await user.keyboard("g");
    const later = Date.now() + 5000;
    const now = Date.now;
    Date.now = () => later;
    try {
      await user.keyboard("h");
    } finally {
      Date.now = now;
    }
    expect(window.location.pathname).toBe("/sources");
  });
});

describe("the other keys", () => {
  it("/ takes the keyboard to the query box", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table", catalog);
    await user.keyboard("/");
    expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Search and filter" }));
  });

  it("Escape closes the side panel", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table&open=ZA-3", catalog);
    expect(screen.getByTestId("panel")).toBeDefined();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByTestId("panel")).toBeNull());
    expect(window.location.search).toBe("?view=table");
  });
});

describe("nothing", () => {
  it("while a field has the keyboard", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table", catalog);
    const box = screen.getByRole("combobox", { name: "Search and filter" });
    await user.click(box);
    await user.keyboard("gh");
    await act(() => Promise.resolve());
    expect(window.location.pathname).toBe("/products");
    expect(box).toHaveValue("gh");
  });

  it("while a menu is open", async () => {
    const user = userEvent.setup();
    renderAt("/sources", catalog);
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByRole("menu");
    await user.keyboard("gh");
    expect(window.location.pathname).toBe("/sources");
  });
});

describe("the palette", () => {
  it("opens with Ctrl+K and lists every page with its keys", async () => {
    const user = userEvent.setup();
    renderAt("/sources", catalog);
    await user.keyboard("{Control>}k{/Control}");
    const palette = await screen.findByRole("dialog");
    const rows = within(palette)
      .getAllByRole("option")
      .map((o) => o.textContent);
    for (const [page, key] of [
      ["Overview", "G O"],
      ["Products", "G P"],
      ["Hardware", "G H"],
      ["Compare", "G C"],
      ["Sources", "G S"],
      ["Problems", "G !"],
    ])
      expect(rows).toContain(`Go to ${page}${key}`);
    expect(rows).toContain("Search/");
    await user.click(within(palette).getByRole("option", { name: /Go to Hardware/ }));
    await waitFor(() => expect(title()).toBe("Hardware"));
  });

  it("gives the keyboard back to the control that had it when closed with Escape", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table", catalog);
    const search = screen.getByRole("combobox", { name: "Search and filter" });
    await user.keyboard("/");
    expect(document.activeElement).toBe(search);
    await user.keyboard("{Control>}k{/Control}");
    const palette = await screen.findByRole("dialog");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(palette).not.toBeInTheDocument());
    expect(document.activeElement).toBe(search);
  });
});
