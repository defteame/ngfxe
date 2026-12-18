// SPDX-License-Identifier: MPL-2.0
// The sound queued before it plays, in the store over the demo core: 1.5 s in a browser unless chosen, kept per browser
// and given to the core at once; a host that keeps its own (the desktop's `ready.audio_queue`) says it.

import { AUDIO_QUEUE_MAX_MS } from "@ngfxe/core";
import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { fakeDeps, started } from "../test/harness";
import { createAppStore } from "./store";
import { audioQueueOf, PAGE_DEFAULT, QUEUE_COST, QUEUES, queueMsOf } from "./audioQueue";

describe("the sound's queue", () => {
  it("offers off, adaptive, 0.4, 0.8, 1.5 and 2 s, says what it does, and reads back only what it offers", () => {
    expect(QUEUES.map((q) => q.ms)).toEqual([0, "adaptive", 400, 800, 1500, 2000]);
    expect(QUEUES.map((q) => q.words)).toEqual(["Off", "Adaptive", "0.4 s", "0.8 s", "1.5 s", "2 s"]);
    // the longest the sound's ring holds with the trim's room (`@ngfxe/core`'s `src/audio-ring.ts`)
    expect(Math.max(...QUEUES.map((q) => queueMsOf(q.ms)))).toBe(AUDIO_QUEUE_MAX_MS);
    // adaptive: kept as its word, its cushion 1.5 s when armed
    expect(audioQueueOf("adaptive", 800)).toBe("adaptive");
    expect(queueMsOf("adaptive")).toBe(1500);
    expect(PAGE_DEFAULT).toBe(1500);
    expect(QUEUE_COST).toBe("Smooths tunes when the emulator runs slow.");
    expect(audioQueueOf("400", 800)).toBe(400);
    expect(audioQueueOf(0, 800)).toBe(0);
    expect(audioQueueOf("1500", 800)).toBe(1500);
    expect(audioQueueOf(2000, 0)).toBe(2000);
    for (const kept of [null, undefined, "", "300", "0.8", "1.5", "2", "2500", "off"])
      expect(audioQueueOf(kept, 800)).toBe(800);
  });

  it("is 1.5 s on a first visit; a person's kept choice stands, 0.8 s as any other", async () => {
    // a first visit: nothing kept, the default
    const first = await started();
    expect(first.deps.stored.get("ngfxe.audioQueue")).toBeUndefined();
    expect(first.store.getState().audioQueue).toBe(1500);
    // a browser that kept 0.8 s (the default before) keeps it
    for (const kept of ["800", "0", "2000"]) {
      const deps = fakeDeps();
      deps.stored.set("ngfxe.audioQueue", kept);
      const store = createAppStore(createMockCore({ tickMs: 20 }), deps);
      await store.getState().start();
      expect(store.getState().audioQueue).toBe(Number(kept));
      expect(deps.stored.get("ngfxe.audioQueue")).toBe(kept);
    }
  });

  it("is 1.5 s in a browser unless chosen, kept in its preferences and given the core at once", async () => {
    const { store, deps, core } = await started();
    expect(store.getState().audioQueue).toBe(1500);
    const said = vi.spyOn(core, "setAudioQueue");
    store.getState().setAudioQueue(0);
    expect(store.getState().audioQueue).toBe(0);
    expect(deps.stored.get("ngfxe.audioQueue")).toBe("0");
    expect(said).toHaveBeenCalledWith(0);
    store.getState().setAudioQueue(400);
    expect(deps.stored.get("ngfxe.audioQueue")).toBe("400");
    store.getState().setAudioQueue(2000);
    expect(deps.stored.get("ngfxe.audioQueue")).toBe("2000");
    expect(said).toHaveBeenLastCalledWith(2000);
    store.getState().setAudioQueue(1500);
    expect(deps.stored.get("ngfxe.audioQueue")).toBe("1500");
    expect(said).toHaveBeenLastCalledWith(1500);
    store.getState().setAudioQueue(400);
    // the same choice again says nothing
    said.mockClear();
    store.getState().setAudioQueue(400);
    expect(said).not.toHaveBeenCalled();
  });
});
