// SPDX-License-Identifier: MPL-2.0
// The product types' list and the inventory's at an address: its state read and written back, a query's issues, a
// fact cell's column, the views' rows and dates, the pictures' size, the cards' details, the compare basket.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { CARD_PX, THUMB_PX } from "../../model/thumbs.ts";
import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { navigate } from "../../shared/lib/router.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);
const rows = () => [...document.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.dataset.row);

afterEach(forgetKept);

describe("a list at its address", () => {
  it("the product types' list reads its state from the address and writes it back", async () => {
    const user = userEvent.setup();
    open("/products?f.family=upp&sort=-year,designator");
    // the A110 (ZA-2) inherits the A100's account (`same_as`), so it folds under it: one row per model
    expect(rows()).toEqual(["ZA-3", "ZC-5", "ZA-1", "ZD-7"]);
    expect(screen.getByTestId("count").textContent).toBe("5 of 12 product types · 4 models");
    // a facet's counts ignore its own filter, so its other values stay listed
    const family = document.querySelector<HTMLElement>("[data-facet=family]");
    if (family === null) throw new Error("no family facet");
    expect(within(family).getByRole("checkbox", { name: "UPP" }).getAttribute("aria-checked")).toBe("true");
    expect([...family.querySelectorAll("label")].map((l) => l.textContent)).toEqual([
      "UPP",
      "RAP",
      "MAD",
      "TIKU",
      "unknown",
    ]);
    await user.type(screen.getByRole("combobox", { name: "Search and filter" }), "has:camera ");
    await waitFor(() => expect(rows()).toEqual(["ZA-1"]));
    // the address follows once typing pauses
    await waitFor(() => expect(address()).toBe("/products?q=has:camera &f.family=upp&sort=-year,designator"));
    // a second facet; then the first one's chip removes it
    const category = document.querySelector<HTMLElement>("[data-facet=category]");
    if (category === null) throw new Error("no category facet");
    await user.click(within(category).getByRole("checkbox", { name: "phone" }));
    expect(address()).toContain("f.category=phone&f.family=upp");
    await user.click(screen.getByRole("button", { name: "Remove Family: UPP" }));
    await waitFor(() => expect(rows()).toEqual(["YA-100", "ZA-1", "ZB-10"]));
    expect(address()).toBe("/products?q=has:camera &f.category=phone&sort=-year,designator");
    // a heading sorts by its column alone
    await user.click(screen.getByRole("button", { name: /^Model/ }));
    expect(address()).toContain("sort=model");
    // grouping makes a heading per group, with its count
    await user.selectOptions(screen.getByRole("combobox", { name: "Group" }), "generation");
    expect([...document.querySelectorAll("tr[data-group]")].map((g) => g.textContent)).toEqual([
      "Generation:DCT-43",
      "Generation:BB51",
    ]);
    expect(address()).toContain("group=generation");
  });

  it("what a query cannot read is said, and the rest applies", () => {
    open("/products?q=family:upp flavour:blue");
    expect(screen.getByTestId("issues").textContent).toContain("no field is called `flavour`");
    expect(screen.getByTestId("count").textContent).toBe("0 of 12 product types");
    expect(screen.getByText(/No product type passes these filters/)).toBeDefined();
  });

  it("a fact cell is a column once it is fetched, and a filter on it waits for it", async () => {
    open("/products?q=parts.display~130x130&cols=designator,parts.display&variants=apart");
    await waitFor(() => expect(rows()).toEqual(["ZA-1", "ZA-2"]));
    expect(document.querySelector("[data-row='ZA-1']")?.textContent).toContain(
      "130x130 passive-matrix colour, 4096 colours",
    );
  });

  it("the gallery and the timeline show the same rows", () => {
    open("/products?view=gallery&f.generation=bb5");
    expect([...document.querySelectorAll<HTMLElement>("[data-card]")].map((c) => c.dataset.card)).toEqual([
      "YA-100",
      "YA-101",
      "YB-200",
    ]);
    cleanup();
    open("/products?view=timeline&axis=announced&group=generation");
    const timeline = screen.getByTestId("timeline");
    // each card's date at its recorded precision, said after its words
    expect(
      [...timeline.querySelectorAll<HTMLElement>("[data-card] [data-axis-date]")].map((c) => c.textContent.trim()),
    ).toEqual([", announced 17 Jun 2003", ", announced 2004", ", announced 26 Sep 2006"]);
    expect(timeline.textContent).toContain("4 product types placed");
    expect(within(timeline).getByRole("link", { name: "8 without this date" }).getAttribute("href")).toContain(
      "no:announced",
    );
  });

  it("every card and row says its date at its own precision, and the gallery is by date by default", () => {
    open("/products?view=gallery&variants=apart");
    const cards = [...document.querySelectorAll<HTMLElement>("[data-card]")];
    const date = (id: string) =>
      document.querySelector<HTMLElement>(`[data-card='${id}'] [data-line='date'] [data-date]`)?.textContent;
    // the release at its precision (day, month, quarter, year); else the announcement or the first build, labelled
    expect(date("YA-101")).toBe("30 Apr 2007");
    expect(date("ZA-1")).toBe("Nov 2003");
    expect(date("ZA-2")).toBe("Q1 2004");
    expect(date("ZD-7")).toBe("2003");
    expect(date("ZA-3")).toBe("announced 2004");
    expect(date("ZC-5")).toBe("first build 14 Jun 2004");
    expect(date("ZB-10")).toBeUndefined();
    // ascending, the undated last
    expect(cards.map((c) => c.dataset.card)).toEqual([
      "XA-1",
      "ZD-7",
      "ZA-1",
      "ZA-3",
      "ZA-2",
      "ZC-5",
      "YA-100",
      "YA-101",
      "XA-2",
      "ZB-10",
      "ZE-9",
      "YB-200",
    ]);
    cleanup();
    // the table keeps the catalog's order, with the date as a column
    open("/products?view=table");
    expect(rows()[0]).toBe("XA-1");
    expect(document.querySelector("[data-row='ZA-3']")?.textContent).toContain("announced 2004");
  });

  it("the inventory is a list of its own, with the same language", () => {
    open("/hardware?q=kind:rf&sort=-product_count");
    expect(rows()).toEqual(["rf-alpha", "rf-beta", "rf-mystery", "rf-cdma"]);
    expect(screen.getByTestId("count").textContent).toBe("4 of 24 inventory items");
  });

  it("the compare basket fills from the list and stays as the pages change", async () => {
    const user = userEvent.setup();
    open("/products?sort=designator");
    await user.click(screen.getByRole("button", { name: "Select" }));
    await user.click(screen.getByRole("checkbox", { name: "Compare ZA-1" }));
    await user.click(screen.getByRole("checkbox", { name: "Compare ZA-3" }));
    expect(screen.getByTestId("compare-link").getAttribute("href")).toBe("/compare?ids=ZA-1,ZA-3");
    navigate("/hardware");
    await waitFor(() => expect(screen.getByTestId("count").textContent).toBe("24 inventory items"));
    expect(screen.getByTestId("compare-link").textContent).toContain("Compare (2)");
  });
});

describe("the pictures' size and the cards' details", () => {
  it("a card's badges stand on a floating ground of their own over its picture, light or dark", () => {
    open("/products?view=gallery");
    const badge = document.querySelector("[data-card] [data-badge]");
    expect(badge).not.toBeNull();
    const ground = badge?.closest("[data-badges]");
    expect(ground?.className).toContain("bg-popover");
    expect(ground?.className).toContain("border-edge");
  });

  it("the pictures' size is chosen once for every view, written to the address and kept in the browser", async () => {
    const user = userEvent.setup();
    open("/products?view=gallery");
    // a card's width: its size's least, the line's room shared
    const width = () => Number.parseFloat(document.querySelector<HTMLElement>("[data-card]")?.style.width ?? "0");
    expect(width()).toBeGreaterThanOrEqual(CARD_PX.m);
    expect(width()).toBeLessThan(CARD_PX.l);
    await user.click(screen.getByRole("radio", { name: "Large" }));
    expect(address()).toContain("thumb=l");
    expect(width()).toBeGreaterThanOrEqual(CARD_PX.l);
    expect(window.localStorage.getItem("ngfxe.catalog.thumb")).toBe('"l"');
    cleanup();
    // the stored size where the address gives none (the timeline), the address's where it does (the table, whose
    // pictures show only when asked)
    open("/products?view=timeline");
    expect(Number.parseFloat(document.querySelector<HTMLElement>("[data-card]")?.style.height ?? "0")).toBe(
      THUMB_PX.l + 2,
    );
    cleanup();
    open("/products?thumb=s");
    expect(document.querySelector("[data-row] [data-picture]")).toBeNull();
    cleanup();
    open("/products?thumb=s&pictures=1");
    expect(document.querySelector<HTMLElement>("[data-row] [data-picture]")?.style.height).toBe(`${THUMB_PX.s}px`);
  });

  it("the cards say what the Details choose — a preset, or fields ticked one by one — each view its own, kept", async () => {
    const user = userEvent.setup();
    open("/products?view=gallery&f.generation=bb5");
    const lines = (id: string) =>
      [...document.querySelectorAll<HTMLElement>(`[data-card='${id}'] [data-line]`)].map((l) => l.dataset.line);
    const line = (id: string, which: string) =>
      document.querySelector(`[data-card='${id}'] [data-line='${which}']`)?.textContent;
    // the default preset's seven lines
    expect(lines("YA-100")).toEqual([
      "model",
      "designator",
      "firmware",
      "date",
      "generation+family+ui",
      "main_asic",
      "pmic",
    ]);
    expect(line("YA-100", "generation+family+ui")).toBe("BB5 · RAP · S60 3rd");
    expect(line("YA-100", "main_asic")).toBe("RAPX v1.1");
    expect(line("YA-100", "pmic")).toBe("RET, TAH");
    // the firmware read, as its build count, under the designator
    expect(line("YA-100", "firmware")).toBe("2 builds");
    expect(line("YB-200", "firmware")).toBe("no firmware read");
    expect(line("YA-100", "date")).toBe("Mar 2007");
    const details = () => screen.getByRole("button", { name: "Details" });
    await user.click(details());
    await user.click(screen.getByRole("menuitemradio", { name: /^Compact/ }));
    expect(address()).toContain("details.gallery=compact");
    expect(lines("YA-100")).toEqual(["model", "designator", "date"]);
    // ticking a field makes a list of the person's, in the order ticked
    await user.click(details());
    await user.click(screen.getByRole("menuitem", { name: "Choose fields…" }));
    const dialog = screen.getByTestId("fields-dialog");
    await user.click(within(dialog).getByRole("checkbox", { name: "UI" }));
    expect(address()).toContain("details.gallery=model,designator,date,badge.category,ui");
    expect(lines("YA-100")).toEqual(["model", "designator", "date", "ui"]);
    await user.click(within(dialog).getByRole("button", { name: "Move UI up" }));
    expect(address()).toContain("details.gallery=model,designator,date,ui,badge.category");
    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(details().dataset.details).toBe("model,designator,date,ui,badge.category");
    // a saved view keeps them
    await user.click(screen.getByRole("button", { name: "Views" }));
    await user.click(screen.getByRole("menuitem", { name: "Save view…" }));
    await user.type(screen.getByRole("textbox", { name: "Name" }), "mine");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(window.localStorage.getItem("ngfxe.catalog.views.products")).toContain(
      "details.gallery=model,designator,date,ui,badge.category",
    );
    cleanup();
    // kept in the browser for the gallery; the timeline keeps its own
    open("/products?view=gallery&f.generation=bb5");
    expect(lines("YA-100")).toEqual(["model", "designator", "date", "ui"]);
    cleanup();
    open("/products?view=timeline");
    expect(screen.getByRole("button", { name: "Details" }).dataset.details).toBe("standard");
    cleanup();
    // what the address says wins
    open("/products?view=gallery&details.gallery=photo-only");
    expect(document.querySelectorAll("[data-card] [data-line]")).toHaveLength(0);
    expect(document.querySelector("[data-card] [data-card-words]")).toBeNull();
  });
});
