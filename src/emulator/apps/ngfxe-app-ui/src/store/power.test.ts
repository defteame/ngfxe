// SPDX-License-Identifier: MPL-2.0
// *Switch on or off* (`pressPower`) on the demo core: on a phone that is on, its state says it is switching off from the
// press until it is off (the core presses once the phone takes it, on some phones seconds later); on one that is off, a
// notice says the key is held. On a communicator it switches the telephone alone, and only closed; on a phone whose key
// opens a list a person switches it off there, its processors running on.

import { describe, expect, it, vi } from "vitest";

import { networkWords } from "../model/status/meterWords";
import { running, runningStore, started } from "../test/harness";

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

  it("switches a communicator's telephone, the rest of it running on, once it is closed", async () => {
    const h = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    const s = () => h.store.getState();
    await running(h);
    await vi.waitFor(
      () => {
        expect(s().phone?.status.net).toBe("registered");
      },
      { timeout: 5000 },
    );
    const cmd = vi.spyOn(h.core, "command");
    // open, its software leaves the key unanswered: not pressed, and said what to do first
    s().setPose(1);
    expect(s().phone?.status).toMatchObject({ pose: 1, telephone: true });
    cmd.mockClear();
    s().pressPower();
    expect(cmd).not.toHaveBeenCalled();
    expect(s().notice?.text).toBe("Close the phone first");
    s().setPose(0);
    for (const on of [false, true]) {
      s().pressPower();
      expect(cmd).toHaveBeenLastCalledWith({ cmd: "power" });
      expect(s().phone?.telephoneTo?.on).toBe(on);
      expect(s().notice?.text).toBe(`Switching the telephone ${on ? "on" : "off"}…`);
      await vi.waitFor(
        () => {
          expect(s().phone?.status.telephone).toBe(on);
        },
        { timeout: 5000 },
      );
      expect(s().phone?.telephoneTo).toBeNull();
      // the phone itself was never off
      expect(s().phone?.poweringOff ?? null).toBeNull();
      expect(s().phone?.status).toMatchObject({ powered: true, pose: 0 });
      const status = s().phone?.status;
      if (!on && status) expect(networkWords(status)).toBe("Telephone off");
    }
    // while it has not told yet whether it is on, only that the key is held
    const p = s().phone;
    if (p) {
      const untold = { ...p.status };
      delete untold.telephone;
      h.store.setState({ phone: { ...p, status: untold } });
    }
    s().pressPower();
    expect(s().notice?.text).toBe("Power key held");
    expect(s().phone?.telephoneTo).toBeNull();
    s().stop(true);
  });

  it("opens the list of a phone that is switched off there, and brings back one that is off", async () => {
    const h = await runningStore("phone:wide", { mock: { tickMs: 20, skins: "wide" } });
    const s = () => h.store.getState();
    const off = (is: boolean) =>
      vi.waitFor(
        () => {
          expect(s().phone?.status).toMatchObject({ powered: !is, switched_off: is });
        },
        { timeout: 5000 },
      );
    const ok = s().phone?.face.names.indexOf("select") ?? -1;
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    s().pressPower();
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "power" });
    expect(s().notice?.text).toBe("The phone shows a list: switch it off there");
    // it waits for a person: nothing says that it is switching off
    expect(s().phone?.poweringOff ?? null).toBeNull();
    await new Promise((done) => setTimeout(done, 1700));
    expect(s().phone?.status).toMatchObject({ powered: true, switched_off: false });
    h.core.pressKey(ok, true);
    h.core.pressKey(ok, false);
    await off(true);
    expect(s().phone?.wasOn).toBe(true);
    s().pressPower();
    expect(s().notice?.text).toBe("Switching the phone on…");
    await off(false);
    s().stop(true);
  });
});
