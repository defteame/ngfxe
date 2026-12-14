// SPDX-License-Identifier: MPL-2.0
// The view a list's bare address opens in, the views kept in this browser, and Select, which ticks the cards and rows
// for the comparison instead of opening them.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, addPhotos, catalogOf, copyOfFixture } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);
const open = (path: string, from = catalog) => renderAt(path, from);
const cards = () => [...document.querySelectorAll<HTMLElement>("[data-card]")].map((c) => c.dataset.card);
const box = (id: string) => screen.getByRole("checkbox", { name: `Compare ${id}` });
const linkOf = (selector: string) => {
  const a = document.querySelector<HTMLElement>(`${selector} a`);
  if (a === null) throw new Error(`no link in ${selector}`);
  return a;
};

afterEach(forgetKept);

describe("the view the list opens in", () => {
  it("opens the products in DCT-4 year by year; an address that says anything, or the person's choice, wins", async () => {
    const user = userEvent.setup();
    const root = copyOfFixture();
    addPhotos(root, "dct4/a100-za1");
    addPhotos(root, "dct4/a200-za3");
    const pictured = await catalogOf(root);
    // the overview's tile, a bare address: every DCT-4 type, pictured or not, grouped by year
    open("/", pictured);
    await user.click(screen.getByRole("link", { name: /Product types\s*12/ }));
    await waitFor(() => expect(address()).toBe("/products"));
    expect(screen.getByRole("radio", { name: "Gallery" }).getAttribute("aria-checked")).toBe("true");
    expect(cards()).toEqual(["ZD-7", "ZA-1", "ZA-3", "ZC-5", "ZB-10", "ZE-9"]);
    expect([...document.querySelectorAll("[data-testid=gallery] [data-group]")].map((b) => b.textContent)).toEqual([
      "Year:20033",
      "Year:20042",
      "Year:none2",
    ]);
    // the generation's filter alone: the two pictured types show their pictures, the others their cards without one
    const pictures = [...document.querySelectorAll<HTMLElement>("[data-card]")].filter((c) => c.querySelector("img"));
    expect(pictures.map((c) => c.dataset.card)).toEqual(["ZA-1", "ZA-3"]);
    expect(screen.getByRole("button", { name: /Generation: DCT-4/ })).toBeDefined();
    // an address that says a view, a filter or an open panel is shown as it says
    for (const at of ["/products?view=table", "/products?f.family=upp", "/products?open=ZA-3"]) {
      forgetKept();
      open(at, pictured);
      expect(address(), at).toBe(at);
      expect(screen.getByTestId("table"), at).toBeDefined();
    }
    // a choice of the person's: an example opened, then made the opening view
    const views = async () => user.click(screen.getByRole("button", { name: "Views" }));
    await views();
    expect(screen.getByTestId("opening").textContent).toBe("Opens in DCT-4, year by year");
    await user.click(screen.getByRole("menuitem", { name: /^Along the years, by family/ }));
    await waitFor(() => expect(address()).toBe("/products?view=timeline&group=family"));
    await views();
    await user.click(screen.getByRole("menuitem", { name: "Open the list in this view" }));
    expect(window.localStorage.getItem("ngfxe.catalog.opening.products")).toBe('"group=family&view=timeline"');
    await views();
    expect(screen.getByTestId("opening").textContent).toBe("Opens in Along the years, by family (your choice)");
    await user.keyboard("{Escape}");
    cleanup();
    open("/products", pictured);
    expect(address()).toBe("/products");
    expect(screen.getByTestId("timeline")).toBeDefined();
    // back to the usual opening
    await views();
    await user.click(screen.getByRole("menuitem", { name: "Open the list as usual" }));
    expect(window.localStorage.getItem("ngfxe.catalog.opening.products")).toBe("null");
    // the inventory's bare address is unaffected
    cleanup();
    open("/hardware", pictured);
    expect(address()).toBe("/hardware");
  });

  it("saves the view shown in this browser, and deletes one of its own after an ask", async () => {
    const user = userEvent.setup();
    open("/products?view=table&f.family=upp");
    await user.click(screen.getByRole("button", { name: "Views" }));
    expect(screen.getByRole("menuitem", { name: /^Delete view…/ })).toHaveAttribute("data-disabled");
    await user.click(screen.getByRole("menuitem", { name: "Save view…" }));
    await user.type(screen.getByRole("textbox", { name: "Name" }), "Mine{Enter}");
    expect(window.localStorage.getItem("ngfxe.catalog.views.products")).toContain('"name":"Mine"');
    await user.click(screen.getByRole("button", { name: "Views" }));
    await user.click(screen.getByRole("menuitem", { name: /^Delete view…/ }));
    const ask = screen.getByRole("alertdialog");
    expect(within(ask).getByText("Delete the view “Mine”?")).toBeDefined();
    await user.click(within(ask).getByRole("button", { name: "Delete" }));
    expect(window.localStorage.getItem("ngfxe.catalog.views.products")).toBe("[]");
  });
});

describe("Select", () => {
  it("shows every box and a press ticks rather than opens, the count and Compare beside it; Escape ends it", async () => {
    const user = userEvent.setup();
    open("/products?view=gallery&sort=designator");
    // before Select, no box shows
    expect(document.querySelector("[data-tick]")).toBeNull();
    expect(screen.queryByTestId("selected")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Select" }));
    expect(screen.getByRole("button", { name: "Select" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByTestId("gallery").dataset.selecting).toBe("true");
    expect(document.querySelectorAll("[data-tick]")).toHaveLength(11);
    // a press on a card ticks it: no panel opens
    await user.click(linkOf("[data-card='ZA-1']"));
    expect(box("ZA-1").getAttribute("aria-checked")).toBe("true");
    expect(document.querySelector<HTMLElement>("[data-card='ZA-1']")?.dataset.ticked).toBe("true");
    expect(address()).toBe("/products?view=gallery&sort=designator");
    expect(screen.queryByTestId("panel")).toBeNull();
    expect(screen.getByTestId("selected").textContent).toBe("1 selected, up to 5");
    expect(screen.getByTestId("select-compare")).toHaveProperty("disabled", true);
    // a second press unticks; another card by the pointer, a third by Space (the card is the checkbox)
    await user.click(linkOf("[data-card='ZA-1']"));
    expect(box("ZA-1").getAttribute("aria-checked")).toBe("false");
    await user.click(linkOf("[data-card='ZA-3']"));
    linkOf("[data-card='YA-100']").focus();
    await user.keyboard(" ");
    expect(linkOf("[data-card='YA-100']").getAttribute("aria-checked")).toBe("true");
    expect(screen.getByTestId("selected").textContent).toBe("2 selected, up to 5");
    expect(screen.getByTestId("select-compare")).toHaveProperty("disabled", false);
    expect(screen.getByTestId("compare-link").getAttribute("href")).toBe("/compare?ids=ZA-3,YA-100");
    // Escape ends it, the ticks kept and shown; a press opens again
    await user.keyboard("{Escape}");
    expect(screen.getByTestId("gallery").dataset.selecting).toBe("false");
    expect(screen.queryByTestId("selected")).toBeNull();
    expect(document.querySelectorAll("[data-tick]")).toHaveLength(2);
    await user.click(linkOf("[data-card='ZC-5']"));
    expect(address()).toBe("/products?sort=designator&view=gallery&open=ZC-5");
    expect(box("ZA-3").getAttribute("aria-checked")).toBe("true");
    await user.click(screen.getByRole("button", { name: "Select" }));
    await user.click(within(screen.getByTestId("select-bar")).getByRole("button", { name: "Remove all" }));
    expect(screen.getByTestId("selected").textContent).toBe("0 selected, up to 5");
    expect(screen.getByTestId("compare-link").textContent).toBe("Compare");
  });

  it("in the table and the timeline: a row's press, its link, Enter, a timeline's card; Compare opens them", async () => {
    const user = userEvent.setup();
    open("/products?view=table&sort=designator");
    const row = (id: string) => {
      const r = document.querySelector<HTMLElement>(`[data-row='${id}']`);
      if (r === null) throw new Error(`no row ${id}`);
      return r;
    };
    await user.click(screen.getByRole("button", { name: "Select" }));
    expect(screen.getByTestId("table").dataset.selecting).toBe("true");
    await user.click(row("ZA-1"));
    expect(box("ZA-1").getAttribute("aria-checked")).toBe("true");
    expect(row("ZA-1").dataset.ticked).toBe("true");
    expect(screen.queryByTestId("panel")).toBeNull();
    const link = row("ZA-3").querySelector<HTMLElement>("td a[href='/products/ZA-3']");
    if (link === null) throw new Error("no link in ZA-3's row");
    await user.click(link);
    expect(box("ZA-3").getAttribute("aria-checked")).toBe("true");
    expect(address()).toBe("/products?view=table&sort=designator");
    // Enter toggles the marked row (the last pressed)
    screen.getByTestId("table").focus();
    await user.keyboard("{Enter}");
    expect(box("ZA-3").getAttribute("aria-checked")).toBe("false");
    await user.keyboard("{Enter}");
    expect(box("ZA-3").getAttribute("aria-checked")).toBe("true");
    await user.click(screen.getByRole("radio", { name: "Timeline" }));
    const card = document.querySelector<HTMLElement>("[data-testid=timeline] [data-card='ZD-7']");
    if (card === null) throw new Error("no ZD-7 on the timeline");
    expect(card.getAttribute("role")).toBe("checkbox");
    expect(card.getAttribute("aria-checked")).toBe("false");
    await user.click(card);
    expect(card.getAttribute("aria-checked")).toBe("true");
    expect(document.querySelector("[data-testid=timeline] [data-tick='ZD-7'] svg")).not.toBeNull();
    expect(screen.getByTestId("selected").textContent).toBe("3 selected, up to 5");
    // Compare opens them in the order ticked
    await user.click(screen.getByTestId("select-compare"));
    expect(address()).toBe("/compare?ids=ZA-1,ZA-3,ZD-7");
  });
});
