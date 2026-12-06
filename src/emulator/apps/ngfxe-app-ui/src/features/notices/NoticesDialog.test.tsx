// SPDX-License-Identifier: MPL-2.0
// Recent notices: every notice the page said lately, whole, newest first, whatever became of its toast; none yet said
// so; Clear lets them go.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { clearRecentNotices, notify } from "@ngfxe/ui-kit/components/sonner";
import { renderIn, started } from "../../test/harness";
import { NoticesDialog } from "./NoticesDialog";

/** The operator's settings, as the core words them on a phone that takes client provisioning. */
const LONG =
  'The operator sends its internet and multimedia settings: on "Connection settings received", press Options, then Save.';

afterEach(() => {
  clearRecentNotices();
});

describe("Recent notices", () => {
  it("shows the notices said lately whole, newest first, and lets them go", async () => {
    const h = await started();
    renderIn(h, <NoticesDialog />);
    act(() => {
      clearRecentNotices();
      h.store.getState().openDialog("notices");
    });
    const dialog = screen.getByRole("dialog", { name: "Recent notices" });
    expect(within(dialog).getByText("No notices yet.")).toBeInTheDocument();
    act(() => {
      notify.info(LONG);
      notify.warning("The gateway is busy", { description: "Try again in a minute." });
    });
    const rows = within(dialog).getAllByRole("listitem");
    const [warned, said] = rows;
    if (warned === undefined || said === undefined) throw new Error("two rows");
    expect(rows.map((r) => r.getAttribute("data-notice"))).toEqual(["warning", "info"]);
    // each whole: its words and its line under them, its kind said, when
    expect(warned.textContent).toContain("The gateway is busy");
    expect(warned.textContent).toContain("Try again in a minute.");
    expect(within(warned).getByLabelText("Warning")).toBeInTheDocument();
    expect(said.textContent).toContain(LONG);
    expect(said.querySelector("time")).not.toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Clear" }));
    expect(within(dialog).getByText("No notices yet.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Clear" })).toBeDisabled();
  });
});
