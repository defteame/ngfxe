// SPDX-License-Identifier: MPL-2.0
// The PCM sink's ring (src/audio-ring.ts, src/audio-worklet.ts): the longest sound queued before it plays — 2 s — held
// as the ring's goal, and the resync's trim past twice the goal, both fit in the ring before its overflow; the
// worklet's `queue` parameter reaches that queue.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { setSinkQueue } from "../src/audio.ts";
import { AUDIO_QUEUE_MAX_MS, CAPACITY, IN_RATE, TARGET } from "../src/audio-ring.ts";

describe("the sound's ring", () => {
  it("holds a 2 s queue and the trim's room past twice it before the overflow", () => {
    expect(AUDIO_QUEUE_MAX_MS).toBe(2000);
    const goal = Math.max(TARGET, (AUDIO_QUEUE_MAX_MS * IN_RATE) / 1000);
    expect(goal).toBe(32000);
    // the trim comes once the fill is past twice the goal: that fill, and a sample more, still fit
    expect(2 * goal + 1).toBeLessThan(CAPACITY);
  });

  it("lets the worklet's queue parameter reach the longest queue, from the ring's own module", () => {
    const worklet = readFileSync(join(import.meta.dirname, "../src/audio-worklet.ts"), "utf8");
    expect(worklet).toMatch(/maxValue: AUDIO_QUEUE_MAX_MS \/ 1000/);
    expect(worklet).toMatch(/from "\.\/audio-ring\.ts"/);
    expect(worklet).not.toMatch(/const CAPACITY =/);
  });
});

describe("a change of queue", () => {
  it("clears adaptive mode and a run's key floor when the page selects a fixed length or off", () => {
    for (const ms of [1500, 0]) {
      const values = new Map<string, number>();
      const parameters = new Map(
        ["queue", "floor", "adaptive"].map((name) => [
          name,
          { setValueAtTime: (value: number) => values.set(name, value) },
        ]),
      );
      const node = { context: { currentTime: 0 }, parameters } as unknown as AudioWorkletNode;
      setSinkQueue(node, 1500, 250, true);
      expect(Object.fromEntries(values)).toEqual({ queue: 1.5, floor: 0.25, adaptive: 1 });
      setSinkQueue(node, ms);
      expect(Object.fromEntries(values)).toEqual({ queue: ms / 1000, floor: TARGET / IN_RATE, adaptive: 0 });
    }
  });
});
