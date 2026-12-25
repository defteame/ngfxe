// SPDX-License-Identifier: MPL-2.0
// The running phone's Status section on the demo core: the second core's row, where the page was asked for one.

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { resolveFlags, setPage } from "../../../core/flags";
import { runningPhone } from "../../../test/app";

/** The Status section of a running phone, on a page opened with the query `search`. */
async function status(search: string): Promise<void> {
  setPage(null, resolveFlags(search, null, null));
  const h = await runningPhone("dies/ab12-0100/r3/final.nor");
  act(() => {
    h.store.getState().setMenu(true, "status");
  });
  expect(screen.getByText("Machine time")).toBeInTheDocument();
}

describe("the Status section", () => {
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
  });

  it("has a row for the second core where the page was asked for one", async () => {
    await status("?secondcore=on");
    expect(screen.getByText("Second core")).toBeInTheDocument();
    expect(screen.getByText("Not used yet")).toBeInTheDocument();
  });

  it("has none where nobody asked", async () => {
    await status("");
    expect(screen.queryByText("Second core")).toBeNull();
  });
});
