// SPDX-License-Identifier: MPL-2.0
// The sources page over the test catalog: a cited id links to its entry, which the page marks and focuses.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);

afterEach(forgetKept);

describe("the sources", () => {
  it("a source cited by its id is a link to its entry on the Sources page, which lists every source by kind", async () => {
    open("/products/ZA-2");
    await waitFor(() => expect(document.querySelector("[data-cell='firmware.census']")).not.toBeNull());
    const census = document.querySelector<HTMLElement>("[data-cell='firmware.census']");
    const link = census === null ? null : within(census).getByRole("link", { name: "census:fixture" });
    expect(link?.getAttribute("href")).toBe("/sources#census%3Afixture");
    expect(link?.getAttribute("title")).toBe("The fixture's firmware census");
    cleanup();
    open("/sources#census%3Afixture");
    const page = screen.getByTestId("sources");
    expect(document.querySelector("[data-page=sources] header")?.textContent).toContain("2 sources");
    expect([...page.querySelectorAll("[data-source]")].map((e) => e.getAttribute("data-source"))).toEqual([
      "census:fixture",
      "reading:fixture",
    ]);
    // the entry the address names is marked and focused
    await waitFor(() => expect(document.activeElement?.id).toBe("census:fixture"));
    expect(screen.getByRole("link", { name: "Sources" }).getAttribute("href")).toBe("/sources");
  });
});
