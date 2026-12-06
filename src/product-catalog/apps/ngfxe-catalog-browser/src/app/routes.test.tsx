// SPDX-License-Identifier: MPL-2.0
// Every route shows its page, named by its title (the page's one `h2`), and an address no route takes shows the
// missing page with a way back.
import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { forgetKept, renderAt } from "../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

const titles = () => [...document.querySelectorAll("main [data-page-title]")].map((h) => h.textContent);

describe("the routes", () => {
  it.each([
    ["/", "Overview"],
    ["/products", "Products"],
    ["/products?view=table&f.family=upp", "Products"],
    ["/products/ZA-1", "Nokia A100"],
    ["/products/ZA-1?tab=hardware", "Nokia A100"],
    ["/products/NOPE-1", "NOPE-1"],
    ["/products/ZA-1/family", "The Nokia A100 and its family"],
    ["/hardware", "Hardware"],
    ["/hardware?part=families", "Hardware"],
    ["/hardware/rf-alpha", "ALPHA618"],
    ["/hardware/nothing-here", "nothing-here"],
    ["/compare", "Compare"],
    ["/compare?ids=ZA-1,ZA-2", "Compare"],
    ["/problems", "Problems"],
    ["/sources", "Sources"],
    ["/nowhere", "Not found"],
    ["/products/ZA-1/family/more", "Not found"],
    ["/problems/ZA-1", "Not found"],
    ["/compare/ZA-1", "Not found"],
  ])("%s is titled %s", async (path, title) => {
    renderAt(path, catalog);
    await waitFor(() => expect(titles()).toEqual([title]));
    expect(document.querySelectorAll("main h2[data-page-title]")).toHaveLength(1);
  });

  it("an address no route takes says so, with a way back", () => {
    renderAt("/nowhere/at/all", catalog);
    expect(screen.getByText("No page is at this address")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "To the overview" })).toHaveAttribute("href", "/");
  });
});
