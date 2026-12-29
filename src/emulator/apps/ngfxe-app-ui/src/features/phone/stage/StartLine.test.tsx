// SPDX-License-Identifier: MPL-2.0
// What a phone's dark display says while the phone starts: closed and open, by the phone's own time, until that
// display's first picture.

import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PhoneStatus } from "../../../core/types";
import { STARTS } from "../../../model/skin/power";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";

const line = () => document.querySelector("[data-start-line]")?.getAttribute("data-start-line") ?? null;

function say(h: Harness, part: Partial<PhoneStatus>): void {
  act(() => {
    const { phone } = h.store.getState();
    if (phone !== null) h.store.setState({ phone: { ...phone, status: { ...phone.status, ...part } } });
  });
}

describe("a phone that starts with its displays dark", () => {
  it("says so in the display in sight, and how far it is, until that has drawn", async () => {
    // a demo phone held still says no status of its own meanwhile
    const h = await runningPhone("phone:communicator", { mock: { still: true, skins: "communicator" } });
    expect(line()).toBeNull();
    say(h, { starting: 124, drawn: false });
    expect(line()).toBe("12");
    expect(screen.getByText(STARTS)).toHaveAttribute("role", "status");
    act(() => {
      h.store.getState().setPose(1);
    });
    say(h, { starting: 610, drawn: false });
    expect(line()).toBe("61");
    say(h, { starting: 640, drawn: true });
    expect(line()).toBeNull();
  });
});
