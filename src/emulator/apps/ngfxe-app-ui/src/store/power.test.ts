// SPDX-License-Identifier: MPL-2.0
// *Switch on or off* (`pressPower`) on the demo core: on a phone that is on, its state says it is switching off from the
// press until it is off (the core presses once the phone takes it, on some phones seconds later); on one that is off, a
// notice says the key is held. On a communicator it switches the telephone alone, and only closed, its telephone
// switched on with the lid open as well (`switchTelephoneOn`); a phone whose key opens a list goes off by the key held
// as any other, its processors running on, and by the list after a tap. The demo's time is the tests' own (`comes`), so
// that a busy host is never too slow for it.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import type { Core, CoreEvents } from "../core/types";
import { telephoneBeing } from "../model/skin/power";
import { networkWords } from "../model/status/meterWords";
import { running, runningStore, started } from "../test/harness";

const KEY = "dies/ab12-0100/r3/final.nor";

/** The demo's time between two looks at it: a tick of its core. */
const TICK_MS = 20;

beforeEach(() => {
  // while a page starts, its time goes on with the host's
  vi.useFakeTimers({ shouldAdvanceTime: true });
});
afterEach(() => {
  vi.useRealTimers();
});

/** Lets the demo's time go on until `is` throws no more: ten seconds of it at the most, however long the host takes. */
async function comes(is: () => void): Promise<void> {
  for (let ms = 0; ms < 10_000; ms += TICK_MS) {
    try {
      is();
      return;
    } catch {
      await vi.advanceTimersByTimeAsync(TICK_MS);
    }
  }
  is();
}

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
    await comes(() => {
      expect(h.store.getState().phone?.status.powered).toBe(false);
    });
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
    const h = await runningStore("phone:communicator", { mock: { tickMs: TICK_MS, skins: "communicator" } });
    const s = () => h.store.getState();
    await running(h);
    await comes(() => {
      expect(s().phone?.status.net).toBe("registered");
    });
    const cmd = vi.spyOn(h.core, "command");
    // open, its software leaves the key unanswered: not pressed, and said what to do first
    s().setPose(1);
    expect(s().phone?.status).toMatchObject({ pose: 1, telephone: true });
    cmd.mockClear();
    s().pressPower();
    expect(cmd).not.toHaveBeenCalled();
    expect(s().notice?.text).toBe("Close lid first");
    s().setPose(0);
    for (const on of [false, true]) {
      s().pressPower();
      expect(cmd).toHaveBeenLastCalledWith({ cmd: on ? "telephone_on" : "power" });
      expect(s().phone?.telephoneTo?.on).toBe(on);
      expect(telephoneBeing(s().phone ?? {})).toBe(`Switching the telephone ${on ? "on" : "off"}…`);
      await comes(() => {
        expect(s().phone?.status.telephone).toBe(on);
      });
      expect(s().phone?.telephoneTo).toBeNull();
      // the phone itself was never off
      expect(s().phone?.poweringOff ?? null).toBeNull();
      expect(s().phone?.status).toMatchObject({ powered: true, pose: 0 });
      const status = s().phone?.status;
      if (!on && status) expect(networkWords(status)).toBe("Telephone off");
    }
    // while it has not told yet whether it is on, only that the key is held; and nothing while the start holds it
    const p = s().phone;
    for (const [starts, says] of [
      [{ starting: 700 }, "The phone is starting"],
      [{}, "Power key held"],
    ] as const) {
      if (p) {
        const untold = { ...p.status, ...starts };
        delete untold.telephone;
        h.store.setState({ phone: { ...p, status: untold } });
      }
      cmd.mockClear();
      s().pressPower();
      expect(cmd).toHaveBeenCalledTimes("starting" in starts ? 0 : 1);
      expect(s().notice?.text).toBe(says);
      expect(s().phone?.telephoneTo).toBeNull();
    }
    s().stop(true);
  });

  it("switches a communicator's telephone on with its lid open, which is open again after it", async () => {
    const h = await runningStore("phone:communicator", { mock: { tickMs: TICK_MS, skins: "communicator" } });
    const s = () => h.store.getState();
    await running(h);
    s().pressPower();
    await comes(() => {
      expect(s().phone?.status.telephone).toBe(false);
    });
    s().setPose(1);
    const cmd = vi.spyOn(h.core, "command");
    s().switchTelephoneOn();
    // asked twice, it is one
    s().switchTelephoneOn();
    expect(cmd.mock.calls).toEqual([[{ cmd: "telephone_on" }]]);
    expect(s().phone?.telephoneTo?.on).toBe(true);
    // closed for the key, which is no news of its own: what is said meanwhile is that it is being switched
    expect(s().phone?.status).toMatchObject({ pose: 0 });
    expect(s().phone?.status.telephone).toBeUndefined();
    expect(telephoneBeing(s().phone ?? {})).toBe("Switching the telephone on…");
    expect(s().notice?.text).not.toBe("The phone is closed");
    await comes(() => {
      expect(s().phone?.status).toMatchObject({ pose: 1, telephone: true });
    });
    expect(s().phone?.telephoneTo).toBeNull();
    // on, it stays on
    cmd.mockClear();
    s().switchTelephoneOn();
    expect(cmd).not.toHaveBeenCalled();
    s().stop(true);
  });

  it("says no longer that the telephone is being switched on once the core has given it up", async () => {
    const opts = { tickMs: TICK_MS, skins: "communicator" } as const;
    const core = createMockCore(opts);
    // a core that tries, and tells nothing of the telephone until it gives it up
    let tries = false;
    const on = core.on.bind(core);
    const command = core.command.bind(core);
    Object.assign(core, {
      on<K extends keyof CoreEvents>(event: K, cb: (e: CoreEvents[K]) => void) {
        if (event !== "status") return on(event, cb);
        return on("status", (status) => {
          const { telephone, ...rest } = status;
          cb((tries || telephone === undefined ? rest : status) as CoreEvents[K]);
        });
      },
      command(c: Parameters<Core["command"]>[0]) {
        if (c.cmd === "telephone_on") tries = true;
        else command(c);
      },
    });
    const h = await runningStore("phone:communicator", { mock: opts, core });
    const s = () => h.store.getState();
    const says = (telephone: boolean | undefined) =>
      comes(() => {
        expect(s().phone?.status.telephone).toBe(telephone);
      });
    await says(true);
    s().pressPower();
    await says(false);
    s().switchTelephoneOn();
    await says(undefined);
    expect(s().phone?.telephoneTo?.on).toBe(true);
    tries = false;
    await says(false);
    expect(s().phone?.telephoneTo).toBeNull();
    s().stop(true);
  });

  it("switches off a phone whose key opens a list, by the key held or in the list, and on again", async () => {
    const h = await runningStore("phone:wide", { mock: { tickMs: TICK_MS, skins: "wide" } });
    const s = () => h.store.getState();
    const off = (is: boolean) =>
      comes(() => {
        expect(s().phone?.status).toMatchObject({ powered: !is, switched_off: is });
      });
    const ok = s().phone?.face.names.indexOf("select") ?? -1;
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    s().pressPower();
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "power" });
    expect(s().phone?.poweringOff).toBeTypeOf("number");
    // on its way: a second press goes nowhere
    s().pressPower();
    expect(cmd).toHaveBeenCalledTimes(1);
    await off(true);
    expect(s().phone?.wasOn).toBe(true);
    expect(s().phone?.poweringOff ?? null).toBeNull();
    s().pressPower();
    await off(false);
    // a tap: the list waits for a person, nothing says that the phone is switching off
    s().phoneCommand({ cmd: "power_tap" });
    expect(s().phone?.poweringOff ?? null).toBeNull();
    await vi.advanceTimersByTimeAsync(400);
    expect(s().phone?.status).toMatchObject({ powered: true, switched_off: false });
    h.core.pressKey(ok, true);
    h.core.pressKey(ok, false);
    await off(true);
    s().stop(true);
  });

  it("is the phone's own power key on a phone that key switches whole", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    h.store.getState().switchTelephoneOn();
    expect(cmd).toHaveBeenCalledWith({ cmd: "power" });
    expect(h.store.getState().phone?.poweringOff).toBeTypeOf("number");
  });
});
