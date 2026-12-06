// SPDX-License-Identifier: MPL-2.0
// A product type's tabs over the test catalog: `?tab` on the page and in the side panel, the evidence tags' meanings,
// a copied path, the builds' natural order.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { natural } from "../../model/sort.ts";
import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { address, forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the test catalog. */
const open = (path: string) => renderAt(path, catalog);

afterEach(forgetKept);

describe("a product type's tabs", () => {
  const selected = (within: ParentNode = document) =>
    within.querySelector<HTMLElement>("[role=tab][aria-selected=true]")?.dataset.tab;

  it("follow ?tab on the page and in the side panel", async () => {
    const user = userEvent.setup();
    open("/products/ZA-1?tab=builds");
    expect(selected()).toBe("builds");
    cleanup();
    open("/products?view=table&open=ZA-1&tab=hardware");
    const panel = screen.getByTestId("panel");
    expect(selected(panel)).toBe("hardware");
    await user.click(within(panel).getByRole("tab", { name: /Photos/ }));
    expect(address()).toContain("open=ZA-1");
    expect(address()).toContain("tab=photos");
    expect(selected(panel)).toBe("photos");
  });

  it("say what the evidence tags shown mean, in words on the page", async () => {
    const user = userEvent.setup();
    open("/products/ZA-1");
    await waitFor(() => expect(document.querySelectorAll("[data-cell]").length).toBeGreaterThan(10));
    const tags = screen.getByTestId("evidence-tags");
    expect(tags).toHaveTextContent("read in a Nokia document or in the firmware");
    await user.click(within(tags).getByText("Evidence tags"));
    expect(tags).toHaveAttribute("open");
  });

  it("copy a folder's path, the button saying Copied", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    open("/products/ZA-1?tab=sources");
    await user.click(await screen.findByRole("button", { name: "Copy the folder" }));
    expect(writeText).toHaveBeenCalledWith("dct4/a100-za1");
    expect(await screen.findByRole("button", { name: "Copied" })).toBeInTheDocument();
  });

  it("sort the builds by version in the natural order", async () => {
    const user = userEvent.setup();
    open("/products/ZA-2?tab=builds");
    const versions = () =>
      [...screen.getByTestId("builds").querySelectorAll<HTMLElement>("tr[data-build] td:nth-child(2)")].map(
        (td) => td.textContent,
      );
    await waitFor(() => expect(versions().length).toBeGreaterThan(1));
    await user.click(screen.getByRole("button", { name: "Version" }));
    expect(versions()).toEqual([...versions()].sort(natural));
    await user.click(screen.getByRole("button", { name: "Version" }));
    expect(versions()).toEqual([...versions()].sort(natural).reverse());
  });
});
