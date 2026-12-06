// SPDX-License-Identifier: MPL-2.0
// The compare over the test catalog: the rows that differ in each part and the toggle that shows them alone, the page
// following the compare set in every tab, the columns moved by their menus and by a drag.
import { act, cleanup, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);

afterEach(forgetKept);

describe("the compare", () => {
  it("the compare marks the rows that differ: the specification first, then the hardware and every fact cell", async () => {
    const user = userEvent.setup();
    const differs = (selector: string) => document.querySelector<HTMLElement>(selector)?.dataset.differs;
    // the specification: the variant's inherited values marked with their type; its own market differs
    open("/compare?ids=ZA-1,ZA-2");
    await waitFor(() => expect(document.querySelector("[data-spec=weight] td[data-from='ZA-1']")).not.toBeNull());
    expect(differs("[data-spec=weight]")).toBe("false");
    expect(differs("[data-spec=market]")).toBe("true");
    expect(document.querySelector("[data-spec=market]")?.textContent).toMatch(/unknown\s*\[U\].*the Americas/);
    expect(screen.getByRole("tab", { name: "Specification" }).getAttribute("aria-selected")).toBe("true");
    // a row that differs says so in its key cell
    expect(document.querySelector("[data-spec=market] th")?.textContent).toBe("Market≠Differs");
    expect(document.querySelector("[data-spec=weight] th")?.textContent).toBe("Weight");
    await user.click(screen.getByRole("tab", { name: "Hardware" }));
    expect(address()).toBe("/compare?ids=ZA-1,ZA-2&part=hardware");
    expect(differs("[data-field=family]")).toBe("false");
    expect(differs("[data-field=main_asic]")).toBe("true");
    expect(differs("[data-kind=rf]")).toBe("true");
    expect(differs("[data-kind=pmic]")).toBe("false");
    expect(document.querySelector("[data-spec]")).toBeNull();
    await user.click(screen.getByRole("tab", { name: "Every fact cell" }));
    await waitFor(() => expect(document.querySelectorAll("[data-cell]").length).toBeGreaterThan(10));
    expect(differs("[data-cell='parts.fm']")).toBe("true");
    const only = screen.getByRole("button", { name: "Only rows that differ" });
    expect(only).toHaveAttribute("aria-pressed", "false");
    await user.click(only);
    expect(only).toHaveAttribute("aria-pressed", "true");
    expect(document.querySelectorAll("tr[data-differs=false]")).toHaveLength(0);
    expect(document.querySelectorAll("tr[data-differs=true]").length).toBeGreaterThan(5);
    await user.click(only);
    expect(document.querySelectorAll("tr[data-differs=false]").length).toBeGreaterThan(0);
    // fewer than two: how to choose them
    cleanup();
    open("/compare?ids=ZA-1");
    expect(screen.getByText("Choose two to five product types")).toBeDefined();
    expect(screen.getByRole("link", { name: "To the products" })).toHaveAttribute("href", "/products");
  });

  it("names the types whose specification is not written above the table, outside its scroll", async () => {
    open("/compare?ids=ZC-5,ZD-7");
    const note = await screen.findByTestId("unwritten");
    expect(note.textContent).toMatch(/^Not written yet for ZC-5, ZD-7: every cell is unknown \[U\]/);
    expect(screen.getByTestId("compare-table").contains(note)).toBe(false);
  });
});

describe("the compare in every tab", () => {
  const SET = "ngfxe.catalog.compare";
  const columns = () => [...document.querySelectorAll<HTMLElement>("th[data-compare]")].map((h) => h.dataset.compare);
  /** Acts as another tab writing the compare set: the browser's `storage` event tells this one. */
  const anotherTab = (ids: string[]) => {
    act(() => {
      const raw = JSON.stringify(ids);
      window.localStorage.setItem(SET, raw);
      window.dispatchEvent(new StorageEvent("storage", { key: SET, newValue: raw }));
    });
  };

  it("the compare page follows the set as another tab changes it, in place; one opened on other names stays", async () => {
    window.localStorage.setItem(SET, '["ZA-1","ZA-2"]');
    open("/compare?ids=ZA-1,ZA-2");
    expect(columns()).toEqual(["ZA-1", "ZA-2"]);
    // another tab ticks one more: the page follows, without a reload
    anotherTab(["ZA-1", "ZA-2", "ZA-3"]);
    await waitFor(() => expect(columns()).toEqual(["ZA-1", "ZA-2", "ZA-3"]));
    expect(address()).toBe("/compare?ids=ZA-1,ZA-2,ZA-3");
    expect(screen.getByTestId("compare-link").textContent).toContain("Compare (3)");
    // then moves one first, then removes one
    anotherTab(["ZA-3", "ZA-1", "ZA-2"]);
    await waitFor(() => expect(address()).toBe("/compare?ids=ZA-3,ZA-1,ZA-2"));
    anotherTab(["ZA-3", "ZA-2"]);
    await waitFor(() => expect(columns()).toEqual(["ZA-3", "ZA-2"]));
    // a page opened on other ids (from a link) stays as it is
    cleanup();
    open("/compare?ids=ZB-10,ZC-5&part=hardware");
    anotherTab(["ZA-1", "ZA-3"]);
    expect(address()).toBe("/compare?ids=ZB-10,ZC-5&part=hardware");
    expect(columns()).toEqual(["ZB-10", "ZC-5"]);
    // the bare address opens the set
    cleanup();
    open("/compare");
    await waitFor(() => expect(address()).toBe("/compare?ids=ZA-1,ZA-3"));
    expect(columns()).toEqual(["ZA-1", "ZA-3"]);
  });

  it("a column's menu moves it earlier and later by the keys; the order goes to the set, the address and the top bar", async () => {
    const user = userEvent.setup();
    window.localStorage.setItem(SET, '["ZA-1","ZA-2","ZA-3"]');
    open("/compare?ids=ZA-1,ZA-2,ZA-3&part=hardware");
    const menu = (id: string) => screen.getByRole("button", { name: `Actions for ${id}` });
    const choose = async (id: string, item: string) => {
      menu(id).focus();
      await user.keyboard("{Enter}");
      const row = await screen.findByRole("menuitem", { name: item });
      row.focus();
      await user.keyboard("{Enter}");
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    };
    await choose("ZA-3", "Move earlier");
    expect(columns()).toEqual(["ZA-1", "ZA-3", "ZA-2"]);
    expect(address()).toBe("/compare?ids=ZA-1,ZA-3,ZA-2&part=hardware");
    expect(window.localStorage.getItem(SET)).toBe('["ZA-1","ZA-3","ZA-2"]');
    expect(screen.getByTestId("compare-link").getAttribute("href")).toBe("/compare?ids=ZA-1,ZA-3,ZA-2");
    // the move is announced
    expect(screen.getByTestId("order-said").textContent).toBe("ZA-3: column 2 of 3");
    await choose("ZA-1", "Move later");
    expect(columns()).toEqual(["ZA-3", "ZA-1", "ZA-2"]);
    // at either end the move is not offered
    menu("ZA-3").focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("menuitem", { name: "Move earlier" })).toHaveAttribute("aria-disabled", "true");
    await user.keyboard("{Escape}");
    // a removed column leaves the set too
    await choose("ZA-1", "Remove from comparison");
    expect(columns()).toEqual(["ZA-3", "ZA-2"]);
    expect(window.localStorage.getItem(SET)).toBe('["ZA-3","ZA-2"]');
    expect(address()).toBe("/compare?ids=ZA-3,ZA-2&part=hardware");
  });

  it("a column's heading dragged to another place moves it; the click that ends the drag opens nothing", () => {
    window.localStorage.setItem(SET, '["ZA-1","ZA-2","ZA-3"]');
    open("/compare?ids=ZA-1,ZA-2,ZA-3&part=hardware");
    // a browser's layout, which happy-dom lacks: 176 px of labels, then 272 px per column
    const rect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
      this: HTMLElement,
    ) {
      const at = [...document.querySelectorAll("th[data-compare]")].indexOf(this);
      const left = at < 0 ? 0 : 176 + at * 272;
      return { left, right: left + 272, top: 0, bottom: 100, width: 272, height: 100, x: left, y: 0 } as DOMRect;
    });
    try {
      const head = document.querySelector<HTMLElement>("th[data-compare='ZA-3']");
      if (head === null) throw new Error("no ZA-3 heading");
      const pointer = (type: string, x: number) =>
        new PointerEvent(type, {
          clientX: x,
          clientY: 50,
          button: 0,
          isPrimary: true,
          pointerType: "mouse",
          bubbles: true,
        });
      act(() => {
        head.dispatchEvent(pointer("pointerdown", 176 + 2 * 272 + 100));
      });
      // a small move is not a drag
      act(() => {
        head.dispatchEvent(pointer("pointermove", 176 + 2 * 272 + 98));
      });
      expect(columns()).toEqual(["ZA-1", "ZA-2", "ZA-3"]);
      // over the first column: shown there while dragged, the address unchanged until the drop
      act(() => {
        head.dispatchEvent(pointer("pointermove", 176 + 60));
      });
      expect(columns()).toEqual(["ZA-3", "ZA-1", "ZA-2"]);
      expect(document.querySelector<HTMLElement>("th[data-compare='ZA-3']")?.dataset.dragging).toBe("true");
      expect(address()).toBe("/compare?ids=ZA-1,ZA-2,ZA-3&part=hardware");
      act(() => {
        head.dispatchEvent(pointer("pointerup", 176 + 60));
      });
      expect(columns()).toEqual(["ZA-3", "ZA-1", "ZA-2"]);
      expect(address()).toBe("/compare?ids=ZA-3,ZA-1,ZA-2&part=hardware");
      expect(window.localStorage.getItem(SET)).toBe('["ZA-3","ZA-1","ZA-2"]');
      // the click that ends the drag opens nothing
      const click = new MouseEvent("click", { bubbles: true, cancelable: true });
      const link = document.querySelector("th[data-compare='ZA-3'] a[href='/products/ZA-3']:not([aria-hidden])");
      link?.dispatchEvent(click);
      expect(click.defaultPrevented).toBe(true);
      expect(address()).toBe("/compare?ids=ZA-3,ZA-1,ZA-2&part=hardware");
    } finally {
      rect.mockRestore();
    }
  });
});
