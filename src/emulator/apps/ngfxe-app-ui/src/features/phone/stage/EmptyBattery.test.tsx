// SPDX-License-Identifier: MPL-2.0
// The note over a phone whose battery is too empty to start: there once the phone was asked and stays dark, its button
// plugs the charger in and hands the keys back to the phone; the power key works again once the battery has enough.

import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { DARK_MS, STARTS_AT } from "../../../model/status/emptyBattery";
import { runningPhone } from "../../../test/app";

const WORDS = "The battery is empty.";
/** For a wait on the phone's own time, which a loaded host makes slowly. */
const LOADED = { timeout: 30_000 };

describe("the note of an empty battery", () => {
  it("stands over the phone beside its keys, and goes as its button plugs the charger in", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 100, battery: "empty" } });
    const phone = () => h.store.getState().phone;
    expect(phone()?.status.powered).toBe(false);
    // nothing until it had its time to start
    expect(screen.queryByText(WORDS)).toBeNull();
    const words = await screen.findByText(WORDS, undefined, LOADED);
    expect(words).toHaveAttribute("role", "status");
    // not among the phone's keys: a press on the button is no key's
    expect(words.closest("[data-phone-keys]")).toBeNull();
    const cmd = vi.spyOn(h.core, "command");
    await userEvent.setup().click(screen.getByRole("button", { name: "Plug in the charger" }));
    expect(cmd.mock.calls.filter(([c]) => c.cmd === "plug")).toEqual([
      [{ cmd: "plug", connector: "charger-jack", accessory: "charger" }],
    ]);
    await waitFor(() => {
      expect(screen.queryByText(WORDS)).toBeNull();
    });
    expect(document.querySelector("[data-phone-keys]")).toHaveFocus();
    // charged a while: its power key switches it on, and no note since
    await waitFor(() => {
      expect(phone()?.status.battery_permille).toBeGreaterThanOrEqual(STARTS_AT);
    }, LOADED);
    act(() => {
      h.store.getState().pressPower();
    });
    await waitFor(() => {
      expect(phone()?.status.powered).toBe(true);
    }, LOADED);
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("isn't there for a phone that starts", async () => {
    // held still three seconds of its time after its start, longer than one may be dark on its way up
    const h = await runningPhone("phone:everyday", { mock: { still: true } });
    const status = h.store.getState().phone?.status;
    expect(status?.powered).toBe(true);
    expect(status?.guest_ms).toBeGreaterThan(DARK_MS);
    expect(screen.queryByText(WORDS)).toBeNull();
  });
});
