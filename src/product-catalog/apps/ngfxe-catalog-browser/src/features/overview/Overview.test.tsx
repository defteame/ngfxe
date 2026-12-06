// SPDX-License-Identifier: MPL-2.0
// The overview over the test catalog: its counts, each a link to the list it counts.
import { screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf, copyOfFixture, edit } from "../../../test/support.ts";
import { forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

/** The app at `path` over the current test catalog. */
const open = (path: string) => renderAt(path, catalog);

afterEach(forgetKept);

describe("the overview", () => {
  it("the overview counts the catalog, every number a link to the list it counts", () => {
    open("/");
    expect(screen.getByRole("link", { name: /Product types\s*12/ }).getAttribute("href")).toBe("/products");
    expect(document.querySelector("[data-stat='Product types']")?.textContent).toMatch(/12 facts\.yaml files read$/);
    const phones = screen.getByRole("link", { name: /Phones\s*11/ });
    expect(phones.getAttribute("href")).toBe("/products?f.category=phone");
    expect(phones.textContent).toMatch(/1 car phone or terminal$/);
    expect(screen.getByRole("link", { name: /With firmware read\s*8/ }).getAttribute("href")).toBe(
      "/products?f.firmware=yes",
    );
    expect(screen.getByRole("link", { name: /Inventory items\s*24/ }).getAttribute("href")).toBe("/hardware");
    expect(screen.getByRole("link", { name: /Problems\s*0/ }).getAttribute("href")).toBe("/problems");
    // a bar is a link to the list filtered to what it counts
    const upp = document.querySelector('a[href="/products?f.family=upp"]');
    expect(upp?.textContent).toMatch(/UPP\s*5/);
    expect(document.querySelector('a[href="/products?r.year=2004..2004"]')?.textContent).toMatch(/3\s*2004/);
    expect(document.querySelector('a[href="/hardware?f.kind=rf"]')?.textContent).toMatch(/RF ICs\s*4/);
    expect(document.title).toBe("Overview · Product catalog");
  });

  it("counts the problems by level, one of each in the singular", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', "model: A100");
    edit(root, "dct4/a200-za3/facts.yaml", 'ui: "S40 2nd"', 'ui: "S40 3rd"');
    renderAt("/", await catalogOf(root));
    expect(document.querySelector("[data-stat=Problems]")?.textContent).toBe("Problems21 unreadable, 1 warning");
  });
});
