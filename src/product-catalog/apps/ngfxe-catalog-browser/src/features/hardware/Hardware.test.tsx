// SPDX-License-Identifier: MPL-2.0
// The hardware inventory's pages over the test catalog: its tabs, an item's page and its carriers, the families' tab.
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);
/** The page's title, its `h2`. */
const pageTitle = () => document.querySelector("main [data-page-title]")?.textContent;

afterEach(forgetKept);

describe("the hardware", () => {
  it("an inventory item's page lists every product type that carries it", async () => {
    open("/hardware/bt-one");
    expect(pageTitle()).toBe("BT-ONE module");
    const carriers = screen.getByTestId("carriers");
    expect([...carriers.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.dataset.row)).toEqual([
      "ZB-10",
      "ZC-5",
      "YA-100",
    ]);
    await waitFor(() => expect(carriers.textContent).toContain("parts.bluetooth"));
    expect(screen.getByText("A part with a program of its own")).toBeDefined();
    expect(screen.getByText("on-chip")).toBeDefined();
  });

  it("a family with a page of its own links to it from the inventory's families", () => {
    open("/hardware?part=families");
    expect(screen.getByTestId("family-page-tiku").getAttribute("href")).toBe("/file/dct4/family-tiku.md");
    expect(screen.queryByTestId("family-page-upp")).toBeNull();
  });

  it("its tabs switch the part, in the address", async () => {
    const user = userEvent.setup();
    open("/hardware");
    expect(screen.getByRole("tab", { name: /^Items/ })).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("tab", { name: /^Kinds/ }));
    expect(address()).toBe("/hardware?part=kinds");
    expect(document.querySelector("[data-kind=rf]")).not.toBeNull();
    // each count a link to its list
    expect(
      [...document.querySelectorAll("[data-kind=rf] a")].map((a) => [a.textContent, a.getAttribute("href")]),
    ).toEqual([
      ["4", "/hardware?f.kind=rf"],
      ["5", "/products?f.kinds=rf"],
    ]);
    await user.click(screen.getByRole("tab", { name: /^Families and nodes/ }));
    expect(address()).toBe("/hardware?part=families");
    expect(document.querySelector("[data-family=upp]")).not.toBeNull();
  });
});
