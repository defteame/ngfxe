// SPDX-License-Identifier: MPL-2.0
// A host's own services: the store over the demo core with the desktop's capabilities and the host's calls (its
// dialogs, folders, cameras and microphones, the DSP choice and the registry it keeps). The web's behaviour is the
// other tests' (the demo core's web capabilities).

import { DESKTOP_CAPABILITIES } from "@ngfxe/core";
import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import type { Core, HostDevices } from "../core/types";
import { fakeDeps } from "../test/harness";
import { createAppStore } from "./store";

/** The demo core as a host with its own services: what it was asked, by call. */
function desktopCore() {
  const core = createMockCore();
  const ready = core.ready.bind(core);
  vi.spyOn(core, "ready").mockImplementation(async () => ({
    ...(await ready()),
    capabilities: [...DESKTOP_CAPABILITIES],
  }));
  const calls: string[] = [];
  const devices: HostDevices = { cameras: ["OBS Virtual Camera", "USB Camera"], mics: ["Microphone"], error: null };
  const host: Partial<Core> = {
    pick: (what) => calls.push(`pick ${what}`),
    openFolder: (key) => calls.push(`folder ${key}`),
    devices: () => Promise.resolve(devices),
    hostCamera: (name) => calls.push(`camera ${name ?? "-"}`),
    hostMic: (name) => calls.push(`mic ${name ?? "-"}`),
    keepDsp: (dsp) => calls.push(`dsp ${dsp}`),
  };
  Object.assign(core, host);
  return { core, calls };
}

async function startedDesktop() {
  const { core, calls } = desktopCore();
  const deps = fakeDeps();
  const pick = vi.spyOn(deps, "pick");
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, calls, store, pick };
}

const tick = () => new Promise((ok) => setTimeout(ok, 0));

describe("a host's own services", () => {
  it("asks the host's own dialog for every picker, never the page's", async () => {
    const { store, calls, pick } = await startedDesktop();
    for (const what of ["images", "folder", "instance", "camera", "mic", "content", "skin", "skin-folder"] as const) {
      store.getState().pick(what);
    }
    expect(calls.filter((c) => c.startsWith("pick"))).toEqual([
      "pick images",
      "pick folder",
      "pick instance",
      "pick camera",
      "pick mic",
      "pick content",
      "pick skin",
      "pick skin_folder",
    ]);
    // a snapshot loads into a running phone only: said, not asked
    store.getState().pick("snapshot");
    expect(store.getState().message?.text).toBe("Start a phone first to load a snapshot");
    expect(pick).not.toHaveBeenCalled();
    store.getState().openFolder("k");
    expect(calls).toContain("folder k");
  });

  it("lists the host's cameras and microphones without a prompt, names them at Power on, lets them go at the close", async () => {
    const { store, calls } = await startedDesktop();
    await tick();
    const s = store.getState();
    // listed at start, none chosen (the options unchanged)
    expect(s.live.camera.devices.map((d) => d.label)).toEqual(["OBS Virtual Camera", "USB Camera"]);
    expect(s.live.camera.outcome?.text).toBe("Found: 2 cameras on this computer");
    expect(s.draft.camera).not.toBe("live");
    // chosen: the options' camera becomes live
    s.chooseLive("camera", "USB Camera");
    expect(store.getState().draft.camera).toBe("live");
    await store.getState().powerOn();
    expect(calls).toContain("camera USB Camera");
    expect(store.getState().waiting).toBeNull();
    // switched while the phone runs, then back to its own scene
    store.getState().switchLive("camera", "OBS Virtual Camera");
    store.getState().switchLive("camera", null);
    expect(calls.slice(-2)).toEqual(["camera OBS Virtual Camera", "camera -"]);
    store.getState().switchLive("mic", "Microphone");
    store.getState().closePhone();
    // the close lets the host's devices go
    expect(calls.at(-1)).toBe("mic -");
  });

  it("keeps the DSP choice where the host keeps it", async () => {
    const { store, calls, core } = await startedDesktop();
    core.setDsp = () => Promise.resolve();
    await store.getState().setDsp("hle");
    expect(calls).toContain("dsp hle");
    expect(store.getState().message?.text).not.toMatch(/module/);
  });
});
