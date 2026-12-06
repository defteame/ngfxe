// SPDX-License-Identifier: MPL-2.0
// A model's family page over the test catalog.
import { cleanup, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../../test/support.ts";
import { forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);
/** The page's title, its `h2`. */
const pageTitle = () => document.querySelector("main [data-page-title]")?.textContent;

afterEach(forgetKept);

describe("the family view", () => {
  it("the family view: the model's types and what each overrides, its line, the phones on its engine", async () => {
    open("/products/ZA-2/family");
    const family = screen.getByTestId("family");
    expect(within(family).getByTestId("types")).toBeDefined();
    expect(pageTitle()).toBe("The Nokia A100 and its family");
    await waitFor(() =>
      expect(document.querySelector("[data-type='ZA-2'] [data-testid=holds]")?.textContent).toBe(
        "overrides: spec.market",
      ),
    );
    expect(document.querySelector("[data-type='ZA-1'] [data-testid=role]")?.textContent).toBe("the model's own folder");
    expect(document.querySelector("[data-type='ZA-2'] [data-testid=role]")?.textContent).toBe("inherits ZA-1");
    expect(document.querySelector("[data-type='ZA-2']")?.getAttribute("data-current")).toBe("true");
    expect(document.querySelector("[data-type='ZA-1']")?.textContent).toMatch(
      /Builds\s*2 builds, 3\.10 to 4\.40, 2004 to 2005/,
    );
    // its line by announcement, the model marked; the successor its specification names
    expect(document.querySelector("[data-model='ZA-1']")).toHaveAttribute("aria-current", "page");
    expect(
      [...document.querySelectorAll<HTMLElement>("[data-testid=line] [data-model]")].map((m) => m.dataset.model),
    ).toEqual(["ZA-1", "ZA-3"]);
    expect(document.querySelector("[data-lineage=successor]")?.textContent).toMatch(/^Successorthe A200 \(ZA-3\)/);
    // the other models on the same main ASIC, with how many items each shares
    expect([...document.querySelectorAll<HTMLElement>("[data-engine]")].map((r) => r.dataset.engine)).toEqual([
      "ZC-5",
      "ZD-7",
    ]);
    cleanup();
    open("/products/ZA-2");
    expect(screen.getByTestId("family-link").getAttribute("href")).toBe("/products/ZA-2/family");
  });
});
