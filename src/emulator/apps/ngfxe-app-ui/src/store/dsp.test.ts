// SPDX-License-Identifier: MPL-2.0
// The DSP a phone runs with, in the store over the demo core: chosen and kept per browser (never in a phone's options),
// not while a phone runs; what LLE mode offers; and a Power on that never does nothing (a phone kept under another
// machine behaviour is asked about; a wait for the browser's camera or microphone prompt is said, and can be given up).

import { describe, expect, it, vi } from "vitest";

import { createMockCore, DEMO_BEHAVIOUR } from "../core/mock";
import type { PhoneState, PhoneStatus } from "../core/types";
import { phoneTitle, titleOf } from "../model/options/dsp";
import { fakeDeps, running, started, wait } from "../test/harness";
import type { MediaDeps } from "./state";
import { createAppStore } from "./store";

const KEY = "dies/ab12-0100/r3/final.nor";
/** The demo's phone with a memory of its own (phones are phones, images images). */
const KEPT = "phone:everyday";

describe("the DSP", () => {
  it("is the phone's own DSP code by default; the stand-in is kept in this browser's preferences", async () => {
    const { store, deps, core } = await started();
    expect(store.getState().dsp).toBe("lle");
    await store.getState().setDsp("hle");
    expect(store.getState()).toMatchObject({ dsp: "hle", dspBusy: false });
    expect(core.dsp()).toBe("hle");
    expect(deps.stored.get("ngfxe.dsp")).toBe("hle");
    // a phone's options hold no DSP
    expect(Object.keys(store.getState().draft)).not.toContain("dsp");
    await store.getState().setDsp("lle");
    expect(deps.stored.get("ngfxe.dsp")).toBe("lle");
  });

  it("is never the stand-in at a restart for a program it has not admitted, a phone started from its image too", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    // the image's build now runs its own DSP code alone (as the 8310's does): a restart asking for the stand-in keeps it
    const library = h.store.getState().library;
    if (!library) throw new Error("no library");
    h.store.setState({
      library: { ...library, images: library.images.map((i) => (i.key === KEY ? { ...i, dsp: ["lle"] } : i)) },
    });
    await h.store.getState().restart("kept", { dsp: "hle" });
    await running(h);
    expect(h.store.getState().dsp).toBe("lle");
  });

  it("is not switched while a phone runs", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    await h.store.getState().setDsp("hle");
    expect(h.store.getState().dsp).toBe("lle");
    expect(h.store.getState().notice?.text ?? h.store.getState().message?.text).toBe("Stop the phone first");
  });

  it("in LLE mode offers the network's commands as the stand-in does, and the title says the speed", async () => {
    const h = await started();
    await h.store.getState().powerOn(KEY);
    await running(h);
    const s = h.store.getState();
    // the phone's own DSP code is the radio: a message's and a call's dialogs, the caller hanging up
    s.runCommand("sms");
    expect(h.store.getState().dialog).toBe("sms");
    s.closeDialog();
    s.runCommand("call");
    expect(h.store.getState().dialog).toBe("call");
    s.closeDialog();
    s.phoneCommand({ cmd: "call", from: "+15550100" });
    await wait(50);
    expect(h.store.getState().phone?.status.call).toBe("ringing");
    s.runCommand("hangup");
    await wait(50);
    expect(h.store.getState().phone?.status.call).toBe("none");
    expect(h.store.getState().notice?.error ?? false).toBe(false);
    const p = h.store.getState().phone;
    expect(p).not.toBeNull();
    if (!p) return;
    type Now = Pick<PhoneStatus, "speed_pct" | "paused"> & { fast?: boolean };
    const title = ({ speed_pct, paused, fast = false }: Now, state: PhoneState = "running") =>
      titleOf(p.face.title, { state, status: { paused, fast } }, speed_pct);
    expect(title({ speed_pct: 24, paused: false })).toBe(`${phoneTitle(p.face.title)} · 24 %`);
    // at real time no more than that; more is an unlimited phone's
    expect(title({ speed_pct: 111, paused: false })).toBe(`${phoneTitle(p.face.title)} · 100 %`);
    expect(title({ speed_pct: 111, paused: false, fast: true })).toBe(`${phoneTitle(p.face.title)} · 111 %`);
    // the core's title in the page's words: the em dash, not the program's name at its head
    expect(phoneTitle("ngfxe -- Nokia 6220 (RH-20) -- RH-20 V a4.08")).toBe("Nokia 6220 (RH-20) — RH-20 V a4.08");
    // the DSP is named nowhere in the title now; paused, the title says so in place of the speed
    expect(title({ speed_pct: 100, paused: false })).not.toMatch(/DSP|LLE|HLE/);
    expect(title({ speed_pct: 100, paused: true })).toBe(`${phoneTitle(p.face.title)} · paused`);
    // a failed phone has none: the last one measured would look as if it ran on
    expect(title({ speed_pct: 100, paused: false }, { ended: "z" })).toBe(phoneTitle(p.face.title));
  });

  it("offers each sound kept whole to save instead of saving it at once", async () => {
    const core = createMockCore({ tickMs: 20 });
    const h = await started({ tickMs: 20 }, core);
    // the core's download of a take (the web core's `sound-lle-*.wav`), as the adapter hands it on
    const wav = new Blob([new Uint8Array(44 + 32_000)]);
    core.emitDownload({ name: "sound-lle-20260928-120000.wav", blob: wav });
    expect(h.deps.saved).toHaveLength(0);
    expect(h.store.getState().sounds).toEqual([
      { name: "sound-lle-20260928-120000.wav", blob: wav, seconds: 1, saved: false, at: Date.UTC(2026, 8, 28, 12) },
    ]);
    h.store.getState().saveSound("sound-lle-20260928-120000.wav");
    expect(h.deps.saved.map((d) => d.name)).toEqual(["sound-lle-20260928-120000.wav"]);
    expect(h.store.getState().sounds[0]?.saved).toBe(true);
  });
});

describe("Power on never does nothing", () => {
  it("asks about a phone kept under another machine behaviour: kept as it is, it powers on", async () => {
    const h = await started({ tickMs: 20, olderKept: true });
    const lib = h.store.getState().library;
    expect(lib?.kept_behaviours).toEqual([[KEPT, DEMO_BEHAVIOUR - 1]]);
    await h.store.getState().powerOn(KEPT);
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().dialog).toBe("kept");
    expect(h.store.getState().keptAsk).toEqual({ key: KEPT, behaviour: DEMO_BEHAVIOUR - 1, ours: DEMO_BEHAVIOUR });
    await h.store.getState().answerKept(true);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
    expect(h.store.getState().dialog).toBeNull();
  });

  it("asks about a phone kept under another machine behaviour: reset, it starts afresh", async () => {
    const h = await started({ tickMs: 20, olderKept: true });
    await h.store.getState().powerOn(KEPT);
    expect(h.store.getState().dialog).toBe("kept");
    await h.store.getState().answerKept(false);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
    // its kept state went first: the list says it no longer is of another behaviour
    expect(h.store.getState().library?.kept_behaviours).toEqual([]);
  });

  it("asks about a phone kept under another machine behaviour: not reset, it does not start", async () => {
    const h = await started({ tickMs: 20, olderKept: true, fail: "reset" });
    await h.store.getState().powerOn(KEPT);
    await h.store.getState().answerKept(false);
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().message?.text).toMatch(/ was not reset: it is open in another tab\./);
    expect(h.store.getState().library?.kept_behaviours).toEqual([[KEPT, DEMO_BEHAVIOUR - 1]]);
  });

  it("asks nothing about a phone kept under another machine behaviour where it starts from a snapshot", async () => {
    const h = await started({ tickMs: 20, olderKept: true });
    const { list } = await h.core.snapshots(KEPT);
    const from = { snapshot: list[0]?.file ?? "" };
    const open = vi.spyOn(h.core, "open");
    await h.store.getState().startPhone(KEPT, from);
    expect(h.store.getState().dialog).toBeNull();
    expect(h.store.getState().keptAsk).toBeNull();
    expect(open).toHaveBeenCalledWith(KEPT, expect.any(Object), from, undefined, undefined);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
  });

  it("says so where that snapshot is an older version's, and offers the new phone", async () => {
    const h = await started({ tickMs: 20, olderKept: true, fail: "older" });
    const { list } = await h.core.snapshots(KEPT);
    const file = list[0]?.file ?? "";
    await h.store.getState().startPhone(KEPT, { snapshot: file });
    expect(h.store.getState().dialog).toBeNull();
    expect(h.store.getState().phone?.state).toMatchObject({ old_snapshot: { key: KEPT, file, later: false } });
  });

  it("says what a Power on waits for — the browser's prompt — and can be given up", async () => {
    const core = createMockCore({ tickMs: 20 });
    // a browser whose prompt is never answered (headful Chrome: getUserMedia pends)
    const media: MediaDeps = {
      devices: () => new Promise(() => undefined),
      open: () => new Promise(() => undefined),
    };
    const deps = { ...fakeDeps(), media };
    const store = createAppStore(core, deps);
    await store.getState().start();
    store.getState().setDraft({ mic_file: "live" });
    void store.getState().powerOn(KEY);
    await wait(5);
    const s = store.getState();
    expect(s.phone).toBeNull();
    expect(s.waiting).toBe("Allow your microphone in the browser's prompt to start");
    expect(s.message?.text).toBe(s.waiting);
    // a second click is answered too, never nothing
    store.setState({ message: null });
    await store.getState().powerOn(KEY);
    expect(store.getState().message?.text).toBe("Allow your microphone in the browser's prompt to start");
    store.getState().cancelPowerOn();
    expect(store.getState()).toMatchObject({ waiting: null });
    expect(store.getState().message?.text).toBe("Not started");
    // and Power on works again once the source is another
    store.getState().setDraft({ mic_file: "" });
    await store.getState().powerOn(KEY);
    expect(store.getState().phone?.key).toBe(KEY);
  });
});
