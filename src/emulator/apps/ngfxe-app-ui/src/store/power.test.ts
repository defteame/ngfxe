// SPDX-License-Identifier: MPL-2.0
// *Switch on or off* (`pressPower`) on the demo core: on a phone that is on, its state says it is switching off from the
// press until it is off (the core presses once the phone takes it, on some phones seconds later); on one that is off, a
// notice says the key is held.

import { describe, expect, it, vi } from "vitest";

import { running, started } from "../test/harness";

const KEY = "dies/ab12-0100/r3/final.nor";

describe("Switch on or off", () => {
  it("says a phone that is on is switching off, until it is off", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    expect(h.store.getState().phone?.status.powered).toBe(true);
    h.store.getState().pressPower();
    expect(cmd).toHaveBeenCalledWith({ cmd: "power" });
    expect(h.store.getState().phone?.poweringOff).toBeTypeOf("number");
    await vi.waitFor(
      () => {
        expect(h.store.getState().phone?.status.powered).toBe(false);
      },
      { timeout: 5000 },
    );
    expect(h.store.getState().phone?.poweringOff ?? null).toBeNull();
    // it was on: its state says Off now (`../features/phone/shell/phoneState.ts`)
    expect(h.store.getState().phone?.wasOn).toBe(true);
    // off: the key held to switch it on, said in a notice, and no switching off
    h.store.getState().pressPower();
    expect(h.store.getState().phone?.poweringOff ?? null).toBeNull();
    expect(h.store.getState().notice?.text).toBe("Power key held");
  });

  it("says only that the key is held with the charger in, which powers a phone that is off too", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    h.store.getState().phoneCommand({ cmd: "plug", connector: "charger-jack", accessory: "charger" });
    expect(h.store.getState().phone?.status).toMatchObject({ powered: true, charger: true });
    h.store.getState().pressPower();
    expect(h.store.getState().phone?.poweringOff ?? null).toBeNull();
    expect(h.store.getState().notice?.text).toBe("Power key held");
  });
});
