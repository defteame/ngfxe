// SPDX-License-Identifier: MPL-2.0
// The note of a phone whose battery is too empty to start: there once the phone was asked and stays dark; its button
// plugs the charger in and hands the keys back to the phone; then that it charges, until the phone draws its battery
// itself; the first words again where the charger is pulled out before that; once there is enough, that the phone is off
// (`./OffNote.tsx`), whose button switches it on.

import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { DARK_MS, STARTS_AT } from "../../../model/status/emptyBattery";
import { runningPhone } from "../../../test/app";

const EMPTY = "The battery is empty";
const CHARGING = "The battery is charging";
const PLUG = { cmd: "plug", connector: "charger-jack", accessory: "charger" } as const;
const KEY = "phone:everyday";
/** For a wait on the phone's own time, which a loaded host makes slowly. */
const LOADED = { timeout: 30_000 };

const note = () => document.querySelector<HTMLElement>("[data-battery-note]");
const off = () => document.querySelector<HTMLElement>("[data-off-note]");

describe("the note of an empty battery", () => {
  it("stands at the stage's foot, then says that it charges until the phone draws its battery", async () => {
    const h = await runningPhone(KEY, { mock: { tickMs: 100, battery: "empty" } });
    const phone = () => h.store.getState().phone;
    expect(phone()?.status.powered).toBe(false);
    // nothing until it had its time to start
    expect(note()).toBeNull();
    const words = await screen.findByText(EMPTY, undefined, LOADED);
    expect(words).toHaveAttribute("role", "status");
    // not on the phone: a press on the button is no key's
    expect(words.closest("[data-note-strip]")).not.toBeNull();
    expect(words.closest("[data-phone-room]")).toBeNull();
    const cmd = vi.spyOn(h.core, "command");
    await userEvent.setup().click(screen.getByRole("button", { name: "Plug in the charger" }));
    expect(cmd.mock.calls.filter(([c]) => c.cmd === "plug")).toEqual([[PLUG]]);
    expect(document.querySelector("[data-phone-keys]")).toHaveFocus();
    // gone with the phone's own picture, which it charges on under
    await waitFor(() => {
      expect(phone()?.status.drawn).toBe(true);
      expect(note()).toBeNull();
    }, LOADED);
    expect(phone()?.status.battery_permille).toBeLessThan(STARTS_AT);
    expect(off()).toBeNull();
    // charged a while: it can be switched on, as any phone that is off
    await waitFor(() => {
      expect(off()).toHaveTextContent("The phone is off");
    }, LOADED);
    expect(phone()?.status.battery_permille).toBeGreaterThanOrEqual(STARTS_AT);
    await userEvent.setup().click(screen.getByRole("button", { name: "Switch it on" }));
    expect(off()).toBeNull();
    expect(h.store.getState().notice?.text).toBe("Power key held");
    expect(phone()?.poweringOff ?? null).toBeNull();
    await waitFor(() => {
      expect(phone()?.status.net).toBe("registered");
    }, LOADED);
    expect([note(), off()]).toEqual([null, null]);
  }, 60_000);

  it("says that it charges without a button, and that it is empty again with the charger out", async () => {
    // held still: the phone stays dark, whatever the host's speed
    const h = await runningPhone(KEY, { mock: { still: true, battery: "empty" } });
    expect(screen.getByText(EMPTY)).toBeVisible();
    const plug = () => {
      act(() => {
        h.store.getState().phoneCommand(PLUG);
      });
    };
    plug();
    expect(screen.getByText(CHARGING)).toHaveAttribute("role", "status");
    expect(screen.queryByText(EMPTY)).toBeNull();
    expect(note()?.querySelector("button")).toBeNull();
    // *Switch on or off* says no more than that the key is held
    act(() => {
      h.store.getState().pressPower();
    });
    expect(h.store.getState().phone?.poweringOff ?? null).toBeNull();
    expect(h.store.getState().notice?.text).toBe("Power key held");
    plug();
    expect(screen.getByText(EMPTY)).toBeVisible();
    expect(screen.getByRole("button", { name: "Plug in the charger" })).toBeVisible();
  });

  it("says that it charges in the phone's next session too, its charger left in", async () => {
    const h = await runningPhone(KEY, { mock: { still: true, battery: "empty" } });
    act(() => {
      h.store.getState().phoneCommand(PLUG);
    });
    act(() => {
      h.store.getState().stop(true);
    });
    await waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    await act(async () => {
      await h.store.getState().powerOn(KEY);
    });
    expect(await screen.findByText(CHARGING)).toBeVisible();
    act(() => {
      h.store.getState().phoneCommand(PLUG);
    });
    expect(screen.getByText(EMPTY)).toBeVisible();
  });

  it("isn't there for a phone that starts", async () => {
    // held still three seconds of its time after its start, longer than one may be dark on its way up
    const h = await runningPhone(KEY, { mock: { still: true } });
    const { phone, pulse } = h.store.getState();
    expect(phone?.status.powered).toBe(true);
    expect(pulse.guest_ms).toBeGreaterThan(DARK_MS);
    expect(note()).toBeNull();
  });
});
