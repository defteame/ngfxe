// SPDX-License-Identifier: MPL-2.0
// The lists over the test catalog: the views and their controls, a model's types folded and apart, the timeline's
// lanes and lineage, the sentences found, the table's headings, rows and row height.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { invalidateTokens, tokenPx } from "@ngfxe/ui-kit/tokens";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);
const open = (path: string) => renderAt(path, catalog);
const rows = () => [...document.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.dataset.row);
const facet = (id: string) => {
  const el = document.querySelector<HTMLElement>(`[data-facet='${id}']`);
  if (el === null) throw new Error(`no facet ${id}`);
  return el;
};

afterEach(() => {
  forgetKept();
  document.documentElement.removeAttribute("data-density");
  invalidateTokens();
});

describe("a list's controls", () => {
  it("writes the view chosen to the address", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    const views = screen.getByRole("radiogroup", { name: "View" });
    expect(within(views).getByRole("radio", { name: "Table" }).getAttribute("aria-checked")).toBe("true");
    await user.click(within(views).getByRole("radio", { name: "Gallery" }));
    expect(address()).toBe("/products?view=gallery");
    expect(document.querySelector("[data-view]")?.getAttribute("data-view")).toBe("gallery");
  });

  it("offers the picture size where the pictures follow it", () => {
    const sizes = (path: string) => {
      forgetKept();
      open(path);
      return screen.queryByRole("radiogroup", { name: "Picture size" }) !== null;
    };
    expect(sizes("/products?view=gallery")).toBe(true);
    expect(sizes("/products?view=timeline")).toBe(true);
    expect(sizes("/products?view=table")).toBe(false);
    expect(sizes("/products?view=table&pictures=1")).toBe(true);
    expect(sizes("/products?view=search&q=radio")).toBe(false);
  });

  it("ticks a facet's value into `f.` and leaves one out into `x.`, by the keyboard too", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    const upp = within(facet("family")).getByRole("checkbox", { name: "UPP" });
    upp.focus();
    await user.keyboard(" ");
    expect(address()).toBe("/products?f.family=upp");
    const leaveOut = within(facet("family")).getByRole("button", { name: "Leave out RAP" });
    leaveOut.focus();
    await user.keyboard("{Enter}");
    expect(address()).toBe("/products?f.family=upp&x.family=rap");
    expect(within(facet("family")).getByRole("button", { name: "Leave out RAP" }).getAttribute("aria-pressed")).toBe(
      "true",
    );
  });

  it("sorts by a heading, and says so on that column alone", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    const head = (title: string) =>
      [...document.querySelectorAll<HTMLElement>("th")].find((th) => th.textContent.startsWith(title));
    expect(document.querySelectorAll("th[aria-sort]")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: /^Model/ }));
    expect(address()).toBe("/products?sort=model");
    expect(head("Model")?.getAttribute("aria-sort")).toBe("ascending");
    await user.click(screen.getByRole("button", { name: /^Model/ }));
    expect(head("Model")?.getAttribute("aria-sort")).toBe("descending");
    expect(document.querySelectorAll("th[aria-sort]")).toHaveLength(1);
    // Shift adds a second key: the first key's column alone says it is sorted
    const designator = document.querySelector<HTMLElement>("button[data-sort=designator]");
    if (designator === null) throw new Error("no designator heading");
    await user.keyboard("{Shift>}");
    await user.click(designator);
    await user.keyboard("{/Shift}");
    expect(address()).toBe("/products?sort=-model,designator");
    expect([...document.querySelectorAll<HTMLElement>("th[aria-sort]")].map((th) => th.textContent)).toEqual([
      head("Model")?.textContent,
    ]);
    expect(head("Model")?.getAttribute("aria-sort")).toBe("descending");
  });

  it("finds a column in the Columns dialog by its search, and adds it", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    await user.click(screen.getByRole("button", { name: "Columns…" }));
    const dialog = screen.getByTestId("fields-dialog");
    await user.type(within(dialog).getByRole("searchbox", { name: "Find a field" }), "battery_mah");
    const boxes = within(dialog).getAllByRole("checkbox");
    expect(boxes.map((b) => b.getAttribute("data-field"))).toEqual(["battery_mah"]);
    // its note describes it, not a tooltip
    expect(boxes[0]).toHaveAccessibleDescription("The battery's capacity");
    await user.click(boxes[0] ?? document.body);
    expect(address()).toMatch(/cols=.*battery_mah/);
    expect([...document.querySelectorAll("th")].some((th) => th.textContent.startsWith("Battery"))).toBe(true);
    // a field this app reads from the catalog's words says so
    await user.clear(within(dialog).getByRole("searchbox", { name: "Find a field" }));
    await user.type(within(dialog).getByRole("searchbox", { name: "Find a field" }), "arrangement");
    expect(dialog.querySelector("[data-field=arrangement]")).toHaveAccessibleDescription(
      "Its processor nodes together (rap + omap1) · Read by this app",
    );
  });

  it("numbers the table's rows for assistive technology, the heading first", () => {
    open("/products?view=table&group=generation");
    const table = screen.getByTestId("table");
    expect(table.getAttribute("aria-rowcount")).toBe(
      String(table.querySelectorAll("tbody tr[aria-rowindex]").length + 1),
    );
    expect(table.querySelector("thead tr")?.getAttribute("aria-rowindex")).toBe("1");
    expect(
      [...table.querySelectorAll("tbody tr[aria-rowindex]")].slice(0, 3).map((r) => r.getAttribute("aria-rowindex")),
    ).toEqual(["2", "3", "4"]);
  });

  it("makes a table's row the density's control height, measured again when the density changes", () => {
    document.documentElement.dataset.density = "compact";
    invalidateTokens();
    open("/products?view=table");
    const height = () => document.querySelector<HTMLElement>("[data-row]")?.style.height;
    const compact = tokenPx("--spacing-control");
    expect(height()).toBe(`${compact}px`);
    act(() => {
      document.documentElement.dataset.density = "comfortable";
      invalidateTokens();
    });
    const comfortable = tokenPx("--spacing-control");
    expect(comfortable).toBeGreaterThan(compact);
    expect(height()).toBe(`${comfortable}px`);
  });
});

describe("the table on a phone's window", () => {
  it("stacks each row as a list's row: its designator and model the title, the other columns its facts", () => {
    // (the test's page lays nothing out: the scroller's width, given by hand)
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.dataset.scroller === "list" ? 390 : 0;
      },
    });
    try {
      open("/products?view=table");
      const table = screen.getByTestId("table");
      const row = table.querySelector<HTMLElement>("tbody tr[data-row]");
      if (row === null) throw new Error("no row");
      // one cell after the lead: the title a link, the facts a muted line of two lines at most
      expect(row.querySelectorAll("td")).toHaveLength(table.querySelectorAll("colgroup col").length);
      const title = row.querySelector("[data-stacked-title]");
      expect(title?.tagName).toBe("A");
      expect(title?.textContent).toMatch(/^\S+\u00a0· \S+$/);
      const facts = row.querySelector("[data-stacked-facts]");
      expect(facts?.className).toContain("line-clamp-2");
      // as a card words them: a generation or a date its value alone, a count or a category led by its column's name
      expect(facts?.textContent).toMatch(/^DCT-3\u00a0· .*\u00a0· Builds:\u00a01\u00a0· Category:\u00a0phone$/);
      // no table wider than the window, its headings read out alone (the toolbar's Sort sorts)
      expect(table.style.width).toBe("100%");
      expect(table.querySelector("thead")?.className).toContain("sr-only");
      const heads = table.querySelectorAll("thead th");
      expect(heads).toHaveLength(row.querySelectorAll("td").length);
      expect(heads[heads.length - 1]?.textContent).toMatch(/^Type designator, Model, Generation, /);
      expect(table.querySelector("thead button")).toBeNull();
    } finally {
      if (width) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    }
  });
});

describe("the lists", () => {
  it("fold a model's types into one row that unfolds; the variants apart on request", async () => {
    const user = userEvent.setup();
    open("/products?f.family=upp");
    expect(document.querySelector<HTMLElement>("[data-row='ZA-1']")?.dataset.model).toBe("2");
    expect(rows()).toEqual(["ZA-1", "ZA-3", "ZC-5", "ZD-7"]);
    await user.click(screen.getByRole("button", { name: "Unfold the 2 product types of A100" }));
    expect(rows()).toEqual(["ZA-1", "ZA-2", "ZA-3", "ZC-5", "ZD-7"]);
    expect(document.querySelector("[data-row='ZA-2']")?.hasAttribute("data-member")).toBe(true);
    // every type apart: the choice is in the address
    await user.click(screen.getByRole("button", { name: "Variants" }));
    await user.click(screen.getByRole("menuitemradio", { name: /^Each type apart/ }));
    expect(address()).toBe("/products?f.family=upp&variants=apart");
    expect(screen.getByTestId("count").textContent).toBe("5 of 12 product types");
    expect(document.querySelector("[data-row][data-model]")).toBeNull();
  });

  it("the timeline's lanes by line, and the lineage drawn from a predecessor to its successor", async () => {
    const user = userEvent.setup();
    open("/products?view=timeline&axis=announced&group=line");
    const timeline = screen.getByTestId("timeline");
    expect([...timeline.querySelectorAll<HTMLElement>("[data-lane]")].map((l) => l.dataset.lane)).toEqual([
      "A-series",
      "[U] unknown",
    ]);
    expect([...timeline.querySelectorAll("[data-lineage]")].map((p) => p.getAttribute("data-lineage"))).toEqual([
      "ZA-1>ZA-3",
    ]);
    expect(screen.getByTestId("lineage-count").textContent).toBe("1 lineage link");
    await user.click(screen.getByRole("checkbox", { name: /^Lineage/ }));
    expect(address()).toBe("/products?group=line&view=timeline&axis=announced&lineage=0");
    expect(screen.getByTestId("timeline").querySelector("[data-lineage]")).toBeNull();
  });

  it("the sentences found: the query's words in the account and the specification, marked, each with its cell", async () => {
    const user = userEvent.setup();
    open(`/products?view=search&q=${encodeURIComponent('"bar with"')}`);
    await waitFor(() => expect(document.querySelectorAll("[data-hits]")).toHaveLength(1));
    const hit = document.querySelector<HTMLElement>("[data-hits='ZA-1'] [data-hit]");
    expect(hit?.dataset.hit).toBe("about.design");
    expect(hit?.querySelector("mark")?.textContent).toBe("bar with");
    expect(screen.getByTestId("search-count").textContent).toMatch(/^1 sentence in 1 product type/);
    // the label on its checks' first line by their tops and the field's lead, never by a box's baseline (a ticked
    // box's would stand 2 px off an empty one's)
    const label = document.querySelector("[data-look-in]");
    expect(label).toHaveClass("text-body", "@lg:pt-(--spacing-field-lead)");
    expect(label?.parentElement).toHaveClass("items-start");
    expect(label?.parentElement).not.toHaveClass("items-baseline");
    // a word only the engineering cells hold: said, then a search there on request
    forgetKept();
    open("/products?view=search&q=accelerator");
    await waitFor(() =>
      expect(screen.getByText(/No sentence of the account, the notable facts, the specification/)).toBeDefined(),
    );
    await user.click(screen.getByRole("button", { name: "Look in the engineering cells too" }));
    expect(address()).toBe("/products?q=accelerator&view=search&in=account,notable,spec,facts");
    await waitFor(() =>
      expect(
        [...document.querySelectorAll("[data-hits='ZA-1'] [data-hit]")].map(
          (h) => `${h.getAttribute("data-of") ?? ""} ${h.getAttribute("data-hit") ?? ""}`,
        ),
      ).toEqual(["ZA-1 parts.camera", "ZA-2 parts.camera"]),
    );
    // no words: what to type
    forgetKept();
    open("/products?view=search");
    expect(screen.getByText(/Words to find in the account and the specification/)).toBeDefined();
  });
});
