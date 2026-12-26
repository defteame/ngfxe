// SPDX-License-Identifier: MPL-2.0
// The running phone's Actions section on the demo core: where the keyboard goes as a call's row goes with its call.

import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { runningPhone } from "../../../test/app";

describe("the row that hangs up", () => {
  it("leaves the keyboard on Incoming call… as its call ends, and where a person took it meanwhile", async () => {
    const h = await runningPhone();
    const user = userEvent.setup();
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    const caller = () => screen.findByRole("button", { name: "+15551234 hangs up" });
    const rings = () => {
      act(() => {
        h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
      });
      return caller();
    };
    const off = () => screen.findByRole("button", { name: /^The caller hangs up/ });
    (await rings()).focus();
    await user.keyboard("{Enter}");
    expect(await off()).toBeDisabled();
    expect(screen.getByRole("button", { name: "Incoming call…" })).toHaveFocus();
    // the keyboard elsewhere as the call ends: left there
    await rings();
    const shot = screen.getByRole("button", { name: "Screenshot" });
    (await caller()).focus();
    shot.focus();
    act(() => {
      h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    });
    await off();
    expect(shot).toHaveFocus();
    // left by a click on the page: nothing takes it back
    (await rings()).focus();
    await user.click(document.body);
    expect(document.body).toHaveFocus();
    act(() => {
      h.store.getState().phoneCommand({ cmd: "hangup", from: "" });
    });
    await waitFor(async () => expect(await off()).toBeDisabled());
    expect(document.body).toHaveFocus();
  });
});
