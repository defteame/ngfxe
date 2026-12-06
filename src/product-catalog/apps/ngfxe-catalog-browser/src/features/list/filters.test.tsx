// SPDX-License-Identifier: MPL-2.0
// The filters in force as chips, and a facet panel that stays still: a tick moves no value and no facet, a facet used
// stays open, and a chip's button takes its filter off everywhere at once.
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);
const open = (path: string) => renderAt(path, catalog);
const facetOrder = () => [...document.querySelectorAll<HTMLElement>("[data-facet]")].map((f) => f.dataset.facet);
const valuesOf = (id: string) =>
  [...document.querySelectorAll<HTMLElement>(`[data-facet='${id}'] [data-value]`)].map((v) => v.textContent);
const chips = () =>
  [...document.querySelectorAll<HTMLElement>("[data-testid=filters] [data-chip]")].map((c) => c.textContent);
const facet = (id: string) => {
  const el = document.querySelector<HTMLElement>(`[data-facet='${id}']`);
  if (el === null) throw new Error(`no facet ${id}`);
  return el;
};

afterEach(forgetKept);

describe("the filters in force, and a facet panel that stays still", () => {
  it("a tick adds a chip and moves nothing in the panel; the chip's button unticks it", async () => {
    const user = userEvent.setup();
    open("/products?f.family=upp");
    const order = facetOrder();
    const radios = valuesOf("radio");
    expect(radios.length).toBeGreaterThan(3);
    // ticking a value low in its facet moves neither the value nor any facet
    const third = within(facet("radio")).getAllByRole("checkbox")[2];
    if (third === undefined) throw new Error("no third radio");
    const name = radios[2]?.replace(/\d+$/, "") ?? "";
    await user.click(third);
    expect(third.getAttribute("aria-checked")).toBe("true");
    expect(facetOrder()).toEqual(order);
    expect(valuesOf("radio")).toEqual(radios);
    expect(chips()).toEqual(["Family: UPP", `Radio: ${name}`]);
    // the facet's head counts its ticks
    expect(facet("radio").querySelector("summary")?.textContent).toMatch(/1$/);
    // the chip's button unticks it in the panel and takes it out of the address
    await user.click(screen.getByRole("button", { name: `Remove Radio: ${name}` }));
    expect(within(facet("radio")).getAllByRole("checkbox")[2]?.getAttribute("aria-checked")).toBe("false");
    expect(address()).toBe("/products?f.family=upp");
    expect(chips()).toEqual(["Family: UPP"]);
    expect(facetOrder()).toEqual(order);
  });

  it("a facet opened by its filter stays open when its last value is unticked in it", async () => {
    const user = userEvent.setup();
    // the UI facet is folded by default, and says how many values it has; a filter on it opens it, in its place
    open("/products?view=table");
    const order = facetOrder();
    expect(facet("ui").dataset.open).toBe("false");
    expect(facet("ui").querySelector("summary")?.textContent).toMatch(/\d+ values$/);
    forgetKept();
    open(`/products?f.ui=${encodeURIComponent("S40 2nd")}`);
    expect(facetOrder()).toEqual(order);
    await user.click(within(facet("ui")).getByRole("checkbox", { name: "S40 2nd" }));
    // with no filter left, the address keeps view=table (the bare address would open the photos by year)
    expect(address()).toBe("/products?view=table");
    expect(facet("ui").dataset.open).toBe("true");
    expect(within(facet("ui")).getByRole("checkbox", { name: "S40 2nd" }).getAttribute("aria-checked")).toBe("false");
    // its summary folds it (by the keyboard: the e2e's facets step)
    const summary = facet("ui").querySelector("summary");
    if (summary === null) throw new Error("no summary");
    await user.click(summary);
    expect(facet("ui").dataset.open).toBe("false");
  });

  it("a term of the query is a chip; its button takes it out of the box's text", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    expect(screen.queryByTestId("filters")).toBeNull();
    const box = screen.getByRole("combobox", { name: "Search and filter" });
    await user.type(box, "has:camera family:upp year>=2003");
    await waitFor(() => expect(chips()).toEqual(["has: camera", "Family: UPP", "Year ≥ 2003"]));
    await user.click(screen.getByRole("button", { name: "Remove Family: UPP" }));
    expect(box).toHaveProperty("value", "has:camera year>=2003");
    expect(address()).toBe("/products?q=has:camera year>=2003");
    expect(chips()).toEqual(["has: camera", "Year ≥ 2003"]);
  });

  it("Remove all takes every filter off, the facets, the ranges and the query, and keeps the view", async () => {
    const user = userEvent.setup();
    open("/products?q=has:camera&f.category=phone&x.ui=S80 2.0&r.year=2003..2006&view=gallery&group=family");
    expect(chips()).toEqual(["Category: phone", "Year: 2003 – 2006", "not UI: S80 2.0", "has: camera"]);
    await user.click(screen.getByTestId("remove-all"));
    expect(address()).toBe("/products?group=family&view=gallery");
    expect(screen.queryByTestId("filters")).toBeNull();
    expect(screen.getByRole("combobox", { name: "Search and filter" })).toHaveProperty("value", "");
    expect(within(facet("category")).getByRole("checkbox", { name: "phone" }).getAttribute("aria-checked")).toBe(
      "false",
    );
  });
});
