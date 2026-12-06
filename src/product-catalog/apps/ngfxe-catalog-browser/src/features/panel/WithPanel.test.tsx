// SPDX-License-Identifier: MPL-2.0
// The side panel over a list: a click opens it, the address holds it, Escape and its close button close it; a click
// the browser takes opens the page in a new tab.
import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);
const rows = () => [...document.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.dataset.row);

afterEach(forgetKept);

describe("the side panel", () => {
  it("a click opens the product type in the side panel, which the address holds; Esc closes it", async () => {
    const user = userEvent.setup();
    open("/products?view=table");
    const row = (id: string) => document.querySelector<HTMLElement>(`[data-row='${id}']`);
    await user.click(row("ZA-3") ?? document.body);
    // the table's view needs no word once the address holds another
    expect(address()).toBe("/products?open=ZA-3");
    const panel = screen.getByTestId("panel");
    expect(panel.dataset.product).toBe("ZA-3");
    expect(row("ZA-3")?.dataset.selected).toBe("true");
    expect(panel.querySelector("[data-panel-title]")?.textContent).toBe("Nokia A200");
    await waitFor(() => expect(within(panel).getByTestId("panel-product").textContent).toContain("ZA-3"));
    expect(within(panel).getByTestId("open-as-page").getAttribute("href")).toBe("/products/ZA-3");
    // another row's click replaces it; the list stays where it is
    await user.click(row("ZA-1") ?? document.body);
    expect(screen.getByTestId("panel").dataset.product).toBe("ZA-1");
    expect(rows()[0]).toBe("XA-1");
    // Esc goes back to the entry before the panel opened
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByTestId("panel")).toBeNull());
    expect(address()).toBe("/products?view=table");
    // a gallery's card opens it too, and its close button closes it
    cleanup();
    open("/products?view=gallery");
    await user.click(document.querySelector<HTMLElement>("[data-card='ZC-5'] a") ?? document.body);
    expect(address()).toBe("/products?view=gallery&open=ZC-5");
    expect(document.querySelector("[data-card='ZC-5']")?.getAttribute("data-selected")).toBe("true");
    await user.click(screen.getByRole("button", { name: "Close the panel" }));
    await waitFor(() => expect(address()).toBe("/products?view=gallery"));
  });

  it("Ctrl-click and the middle button open the page in a new tab, not the panel", async () => {
    const spy = vi.spyOn(window, "open").mockImplementation(() => null);
    const opened = spy.mock.calls;
    try {
      const user = userEvent.setup();
      open("/products?view=table");
      const row = document.querySelector<HTMLElement>("[data-row='ZA-3']");
      if (row === null) throw new Error("no row");
      await user.keyboard("{Control>}");
      await user.click(row);
      await user.keyboard("{/Control}");
      expect(opened).toEqual([["/products/ZA-3", "_blank", "noopener"]]);
      expect(address()).toBe("/products?view=table");
      fireEvent(row, new MouseEvent("auxclick", { button: 1, bubbles: true }));
      expect(opened).toHaveLength(2);
      expect(screen.queryByTestId("panel")).toBeNull();
    } finally {
      spy.mockRestore();
    }
  });
});
