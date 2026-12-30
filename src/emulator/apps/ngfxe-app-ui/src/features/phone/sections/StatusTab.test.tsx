// SPDX-License-Identifier: MPL-2.0
// The running phone's Status section on the demo core: the lights, the machine's time and its steps, which no bar has,
// and the second core's row, where the page was asked for one.

import { act, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { resolveFlags, setPage } from "../../../core/flags";
import type { PhoneStatus } from "../../../core/types";
import { runningPhone } from "../../../test/app";
import { handCore, reportOf } from "../../../test/harness";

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

  it("has both lights, the machine's time and its steps as each report says them, and while the phone is paused", async () => {
    const { core, emit } = handCore({ still: true });
    const h = await runningPhone("dies/ab12-0100/r3/final.nor", { core });
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    const rows = within(screen.getByRole("region", { name: "Status" }));
    const read = (now: Partial<PhoneStatus>) => {
      act(() => {
        emit("status", reportOf(h, { powered: true, ...now }));
      });
      return ["Screen light", "Keypad light", "Machine time", "Steps", "Speed"].map(
        (label) => rows.getByText(label).closest("dt")?.nextElementSibling?.textContent,
      );
    };
    const lit = { display_light: 100, keypad_light: 60, guest_ms: 3_725_000, steps: 5_858_447_359 };
    expect(read(lit).slice(0, 4)).toEqual(["100 %", "60 %", "01:02:05", "5,858,447,359"]);
    const dark = { display_light: 0, keypad_light: 0, guest_ms: 3_726_000, steps: 5_884_447_359 };
    expect(read(dark).slice(0, 4)).toEqual(["Off", "Off", "01:02:06", "5,884,447,359"]);
    // paused: they stand as they were, and move on with the phone
    expect(read({ paused: true })).toEqual(["Off", "Off", "01:02:06", "5,884,447,359", "Paused"]);
    expect(read({ ...lit, paused: false, guest_ms: 3_727_000 }).slice(0, 3)).toEqual(["100 %", "60 %", "01:02:07"]);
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
