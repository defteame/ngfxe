// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service in the store: what it keeps while the phone runs, when the phone's synchronisation ended,
// and files too large to add.

import { describe, expect, it, vi } from "vitest";

import type { DemoCore } from "../core/mock";
import type { Core, SyncKept, Via } from "../core/types";
import { SYNC_FILES_MAX, SYNC_INFRARED_AGAIN, SYNC_OFF } from "../model/messages/sync";
import { running, started } from "../test/harness";
import type { AppState } from "./state";
import { NO_SYNC, START_SCREEN_MS, syncSlice } from "./sync";

const KEPT: SyncKept = {
  ...NO_SYNC.kept,
  files: [{ name: "contacts.vcf", data_url: "data:text/vcard;base64,QkVHSU4=" }],
};

/** The slice alone, of a phone that synchronises over `via`: what it does, and events told to it. */
function alone(via: Via) {
  const told = new Map<string, (e: unknown) => void>();
  const [synchronise, stopSynchronise, phoneCommand] = [vi.fn(), vi.fn(), vi.fn()];
  const core = {
    on: (name: string, f: (e: unknown) => void) => {
      told.set(name, f);
      return () => undefined;
    },
    synchronise,
    stopSynchronise,
  } as unknown as Core;
  let state = {
    phone: { face: { sync_way: { via, before: [] } } },
    sync: NO_SYNC,
    phoneCommand,
  } as unknown as AppState;
  syncSlice(
    core,
    (part) => {
      state = { ...state, ...(part as Partial<AppState>) };
    },
    () => state,
    () => undefined,
  );
  return {
    synchronise,
    stopSynchronise,
    phoneCommand,
    pc: () => state.sync.pc,
    tell: (name: string, e: unknown) => told.get(name)?.(e),
  };
}

describe("a phone that restarts before it synchronises", () => {
  it("is synchronised over the link that was asked for", () => {
    const { synchronise, tell } = alone("infrared");
    tell("pcSync", { stage: "restarting", over: "bluetooth" });
    tell("status", { powered: false, guest_ms: 1_000 });
    tell("status", { powered: true, guest_ms: 2_000 });
    tell("status", { powered: true, guest_ms: 2_000 + START_SCREEN_MS });
    expect(synchronise.mock.calls).toEqual([[{ over: "bluetooth" }]]);
  });

  it("is switched on once it went off, and synchronised at its start screen", () => {
    const { synchronise, phoneCommand, tell } = alone("usb");
    const status = (powered: boolean, guest_ms: number) => tell("status", { powered, guest_ms });
    status(false, 0);
    expect(phoneCommand).not.toHaveBeenCalled();
    tell("pcSync", { stage: "restarting" });
    status(true, START_SCREEN_MS * 2);
    status(false, START_SCREEN_MS * 2 + 3000);
    status(false, START_SCREEN_MS * 2 + 3100);
    expect(phoneCommand.mock.calls).toEqual([[{ cmd: "power" }]]);
    status(true, START_SCREEN_MS * 2 + 5000);
    status(true, START_SCREEN_MS * 3 + 4999);
    expect(synchronise).not.toHaveBeenCalled();
    status(true, START_SCREEN_MS * 3 + 5000);
    status(true, START_SCREEN_MS * 3 + 5100);
    expect(synchronise).toHaveBeenCalledOnce();
  });

  it("is left off once its person cancelled, and by infrared left to its person", () => {
    const { synchronise, phoneCommand, pc, tell } = alone("infrared");
    const status = (powered: boolean, guest_ms: number) => tell("status", { powered, guest_ms });
    tell("pcSync", { stage: "restarting" });
    tell("pcSync", { stage: "failed", why: "Cancelled." });
    status(false, 1000);
    expect(phoneCommand).not.toHaveBeenCalled();
    tell("pcSync", { stage: "restarting" });
    status(false, 2000);
    status(true, 3000);
    status(true, 3000 + START_SCREEN_MS);
    expect(phoneCommand).toHaveBeenCalledOnce();
    expect(synchronise).not.toHaveBeenCalled();
    expect(pc()).toEqual({ stage: "failed", why: SYNC_INFRARED_AGAIN });
  });

  it("is sent its own Sync program's settings once that can have them, after a restart too", () => {
    const { synchronise, phoneCommand, pc, tell } = alone("infrared");
    const settings = { cmd: "settings", what: "sync" };
    tell("pcSync", { stage: "running", air: true });
    tell("pcSync", { stage: "ready", air: true });
    expect(phoneCommand.mock.calls).toEqual([[settings]]);
    tell("pcSync", { stage: "restarting", air: true });
    tell("status", { powered: false, guest_ms: 2000 });
    tell("status", { powered: true, guest_ms: 3000 });
    tell("status", { powered: true, guest_ms: 3000 + START_SCREEN_MS });
    expect(phoneCommand.mock.calls).toEqual([[settings], [{ cmd: "power" }], [settings]]);
    expect(pc()).toEqual({ stage: "ready", air: true });
    expect(synchronise).not.toHaveBeenCalled();
  });
});

describe("a phone that is off", () => {
  it("ends a synchronisation with the computer at once, and is why", () => {
    const { stopSynchronise, pc, tell } = alone("cable");
    const stopped = { stage: "failed", why: "Cancelled." };
    tell("status", { powered: false, guest_ms: 0 });
    expect(stopSynchronise).not.toHaveBeenCalled();
    for (const stage of ["waiting", "running"]) {
      stopSynchronise.mockClear();
      tell("pcSync", { stage });
      tell("status", { powered: true, guest_ms: 1000 });
      expect(stopSynchronise).not.toHaveBeenCalled();
      tell("status", { powered: false, guest_ms: 2000 });
      tell("status", { powered: false, guest_ms: 2100 });
      expect(stopSynchronise).toHaveBeenCalledOnce();
      tell("pcSync", stopped);
      expect(pc()).toEqual({ stage: "failed", why: SYNC_OFF });
    }
    // the next one is its person's to cancel
    tell("status", { powered: true, guest_ms: 3000 });
    tell("pcSync", { stage: "running" });
    tell("pcSync", stopped);
    expect(pc()).toEqual(stopped);
  });

  it("is why one ended, though its cable went first", () => {
    const { stopSynchronise, pc, tell } = alone("cable");
    const out = { stage: "failed", why: "The cable was taken out." };
    tell("status", { powered: true, guest_ms: 1000 });
    tell("pcSync", { stage: "running" });
    tell("pcSync", out);
    tell("status", { powered: true, guest_ms: 1100 });
    expect(pc()).toEqual(out);
    tell("status", { powered: false, guest_ms: 1200 });
    expect(pc()).toEqual({ stage: "failed", why: SYNC_OFF });
    expect(stopSynchronise).not.toHaveBeenCalled();
  });
});

describe("the Sync service's lists", () => {
  it("stay while the phone runs, with the time it was seen to end, and go when it stops", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toBe(NO_SYNC);
    await h.store.getState().powerOn();
    await running(h);
    // the end of long ago a snapshot brings has no time
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toMatchObject({ stage: "done", kept: KEPT, at: null });
    core.emitSync({ stage: "running", counts: [], kept: null });
    expect(h.store.getState().sync).toMatchObject({ stage: "running", kept: KEPT, at: null });
    core.emitSync({ stage: "done", counts: [], kept: null });
    const { at } = h.store.getState().sync;
    expect(at).not.toBeNull();
    // entries added after it keep its time
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync.at).toBe(at);
    h.store.getState().forgetSync();
    expect(h.store.getState().sync).toBe(NO_SYNC);
  });

  it("go as the phone starts again, until the service it starts with tells its own", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    await h.store.getState().powerOn();
    await running(h);
    core.emitSync({ stage: "ended", counts: [], kept: KEPT });
    core.emitPcSync({ stage: "failed", why: SYNC_OFF });
    await h.store.getState().restart("kept");
    expect(h.store.getState().sync).toBe(NO_SYNC);
    await running(h);
    core.emitSync({ stage: "none", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toMatchObject({ stage: "none", kept: KEPT, pc: { stage: "none" } });
  });

  it("keep how one with the computer went until the phone begins its own", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    core.emitPcSync({ stage: "running" });
    expect(h.store.getState().sync).toBe(NO_SYNC);
    await h.store.getState().powerOn();
    await running(h);
    core.emitPcSync({ stage: "running" });
    core.emitPcSync({ stage: "done" });
    expect(h.store.getState().sync).toMatchObject({ stage: "none", at: null, pc: { stage: "done" } });
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    const { at } = h.store.getState().sync;
    expect(at).not.toBeNull();
    core.emitSync({ stage: "done", counts: [], kept: KEPT });
    expect(h.store.getState().sync).toMatchObject({ stage: "done", at, pc: { stage: "done" } });
    core.emitSync({ stage: "running", counts: [], kept: null });
    expect(h.store.getState().sync).toMatchObject({ stage: "running", at: null, pc: { stage: "none" } });
  });

  it("keep why one with the computer broke off, as what it left comes back", async () => {
    const h = await started();
    const core = h.core as DemoCore;
    await h.store.getState().powerOn();
    await running(h);
    const out = { stage: "failed" as const, why: "The cable was taken out before the end." };
    for (const before of ["none", "done"] as const) {
      core.emitSync({ stage: before, counts: [], kept: KEPT });
      core.emitPcSync({ stage: "running" });
      core.emitPcSync(out);
      core.emitSync({ stage: "ended", counts: [], kept: KEPT });
      expect(h.store.getState().sync).toMatchObject({ stage: "ended", kept: KEPT, pc: out });
    }
    // the phone's own that ends the same way has no reason from the computer
    core.emitSync({ stage: "running", counts: [], kept: null });
    core.emitSync({ stage: "ended", counts: [], kept: KEPT });
    expect(h.store.getState().sync.pc).toEqual({ stage: "none" });
  });

  it("take no more than the service keeps", async () => {
    const h = await started();
    await h.store.getState().powerOn();
    await running(h);
    const cmd = vi.spyOn(h.core, "command");
    await h.store.getState().addToSync([new File([new Uint8Array(SYNC_FILES_MAX + 1)], "all.vcf")]);
    expect(cmd).not.toHaveBeenCalled();
    expect(h.store.getState().message).toMatchObject({ error: true, text: "all.vcf is larger than 4.2 MB" });
  });
});
