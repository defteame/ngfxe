// SPDX-License-Identifier: MPL-2.0
// A move to another page names it (the tab's title, said politely) and takes the focus to its title; a change within
// a page (a replace, another of its tabs) does none of it; the side panel opened takes the focus to its heading.
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { navigate } from "../shared/lib/router.ts";
import { forgetKept, renderAt } from "../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

const said = () => screen.getByTestId("announced").textContent;

describe("a move", () => {
  it("to another page moves the focus to its title, says it and names the tab", async () => {
    renderAt("/sources", catalog);
    expect(document.title).toBe("Sources · Product catalog");
    expect(said()).toBe("");
    act(() => navigate("/products/ZA-1"));
    await waitFor(() => expect(document.activeElement?.textContent).toBe("Nokia A100"));
    expect(document.activeElement?.tagName).toBe("H2");
    expect(said()).toBe("Nokia A100");
    expect(document.title).toBe("Nokia A100 · Product catalog");
  });

  it("within a page (a replace) leaves the focus and says nothing", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table", catalog);
    const box = screen.getByRole("combobox", { name: "Search and filter" });
    await user.click(box);
    act(() => navigate("/products?view=table&f.family=upp", { replace: true }));
    await act(() => new Promise((r) => requestAnimationFrame(r)));
    expect(document.activeElement).toBe(box);
    expect(said()).toBe("");
  });

  it.each([
    ["/hardware", /^Items/, "?part=kinds", /^Kinds/],
    ["/products/ZA-1", /^Facts/, "?tab=photos", /^Photos/],
    ["/compare?ids=ZA-1,ZA-2", /^Specification/, "?ids=ZA-1,ZA-2&part=hardware", /^Hardware/],
  ])("to the next of %s's tabs keeps the focus on the tabs and adds no entry", async (path, first, search, next) => {
    const user = userEvent.setup();
    renderAt(path, catalog);
    const entries = window.history.length;
    act(() => screen.getByRole("tab", { name: first }).focus());
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(window.location.search).toBe(search));
    await act(() => new Promise((r) => requestAnimationFrame(r)));
    expect(document.activeElement).toBe(screen.getByRole("tab", { name: next }));
    expect(window.history.length).toBe(entries);
    expect(said()).toBe("");
  });

  it("that opens the side panel moves the focus to its heading", async () => {
    const user = userEvent.setup();
    renderAt("/products?view=table", catalog);
    await user.click(document.querySelector<HTMLElement>("[data-row='ZA-3']") ?? document.body);
    await waitFor(() => expect(document.activeElement?.hasAttribute("data-panel-title")).toBe(true));
    expect(document.activeElement?.textContent).toBe("Nokia A200");
  });
});
