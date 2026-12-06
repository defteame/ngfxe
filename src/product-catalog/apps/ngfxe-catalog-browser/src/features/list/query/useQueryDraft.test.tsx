// SPDX-License-Identifier: MPL-2.0
// Tests the query box's draft on a list: the list follows each key, the address and the sentences' search only the
// pause after typing; a query changed from outside (a chip removed, Back) replaces the draft.
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FIXTURE, catalogOf } from "../../../../test/support.ts";
import { navigate } from "../../../shared/lib/router.ts";
import { address, forgetKept, renderAt } from "../../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

const box = () => screen.getByRole<HTMLInputElement>("combobox", { name: "Search and filter" });
const rows = () => [...document.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.dataset.row);

describe("the query box's draft", () => {
  it("typing 20 characters writes the address at most twice and searches the sentences once", async () => {
    const user = userEvent.setup({ delay: null });
    const { api } = renderAt("/products?view=search", catalog);
    const replace = vi.spyOn(window.history, "replaceState");
    const push = vi.spyOn(window.history, "pushState");
    await user.type(box(), "radio or the battery");
    await waitFor(() => expect(address()).toBe("/products?q=radio or the battery&view=search"));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 300));
    });
    expect(replace.mock.calls.length + push.mock.calls.length).toBeLessThanOrEqual(2);
    expect(api.asked.filter((k) => k.startsWith("search/"))).toHaveLength(1);
  });

  it("the list follows the draft before the address does", async () => {
    const user = userEvent.setup({ delay: null });
    renderAt("/products?f.family=upp&variants=apart", catalog);
    await user.type(box(), "za-3");
    await waitFor(() => expect(rows()).toEqual(["ZA-3"]));
    await waitFor(() => expect(address()).toBe("/products?q=za-3&f.family=upp&variants=apart"));
  });

  it("Enter writes the draft at once", async () => {
    const user = userEvent.setup({ delay: null });
    renderAt("/products?view=table", catalog);
    const replace = vi.spyOn(window.history, "replaceState");
    await user.type(box(), "za-1{Enter}");
    expect(address()).toBe("/products?q=za-1");
    expect(replace).toHaveBeenCalledTimes(1);
  });

  it("is replaced when a chip takes its term out", async () => {
    const user = userEvent.setup();
    renderAt("/products?q=has:camera family:upp&view=table", catalog);
    expect(box().value).toBe("has:camera family:upp");
    await user.click(screen.getByRole("button", { name: /^Remove .*camera/i }));
    await waitFor(() => expect(box().value).toBe("family:upp"));
    expect(address()).toBe("/products?q=family:upp");
  });

  it("is replaced on Back", async () => {
    renderAt("/products?q=za-1&view=table", catalog);
    act(() => navigate("/products?q=za-3&view=table"));
    expect(box().value).toBe("za-3");
    await act(async () => {
      window.history.back();
      await new Promise((r) => setTimeout(r, 50));
    });
    await waitFor(() => expect(box().value).toBe("za-1"));
  });
});
