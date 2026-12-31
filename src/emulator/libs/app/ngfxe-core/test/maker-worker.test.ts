// SPDX-License-Identifier: MPL-2.0
// A maker's own worker (src/maker-worker.ts) on a scope made here: a second worker's maker runs the module it is handed
// and loads its own where it is given none, every other loads its own at once; the answers for a worker that reads no
// messages wait for room in the ring, but for one the ring could never take.

import { afterEach, describe, expect, it, vi } from "vitest";

import { ringBuffer, ringLongest, ringReader } from "../src/maker-ring.ts";
import { runMakerWorker } from "../src/maker-worker.ts";

const MODULE = new WebAssembly.Module(Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0));

/** A maker's worker named `name` that makes `out` of a job; what it was loaded with, and what it posted. */
function maker(name: string, out: (job: Uint8Array) => Uint8Array = (job) => job) {
  const posted: unknown[] = [];
  const scope = {
    name,
    onmessage: null as ((ev: { data: object }) => void) | null,
    postMessage: (m: unknown) => void posted.push(m),
  };
  vi.stubGlobal("self", scope);
  const load = vi.fn((_?: { module_or_path: WebAssembly.Module }) => Promise.resolve());
  const runs = runMakerWorker({ default: load, xlat_make: out });
  const tell = (data: object) => scope.onmessage?.({ data });
  return { load, posted, runs, tell };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("a maker's module", () => {
  it("is the one a second worker hands it", async () => {
    const m = maker("ngfxe-xlat-maker-second");
    await Promise.resolve();
    expect(m.load).not.toHaveBeenCalled();
    m.tell({ module: MODULE });
    await m.runs;
    expect(m.load.mock.calls).toEqual([[{ module_or_path: MODULE }]]);
  });

  it("is its own where that worker can hand it none", async () => {
    const m = maker("ngfxe-xlat-maker-second");
    m.tell({ module: null });
    await m.runs;
    expect(m.load.mock.calls).toEqual([[]]);
  });

  it("is its own at once beside the machine's worker", async () => {
    const m = maker("ngfxe-xlat-maker-0");
    await m.runs;
    expect(m.load.mock.calls).toEqual([[]]);
  });
});

describe("the answers for a worker that reads no messages", () => {
  it("wait for room in the ring", async () => {
    const m = maker("ngfxe-xlat-maker-0", (job) => new Uint8Array(400).fill(job[0] ?? 0));
    await m.runs;
    const ring = ringBuffer(1024);
    const read = ringReader(ring);
    const taken: number[][] = [];
    const wait = vi.spyOn(Atomics, "wait").mockImplementation(() => {
      const [id, out] = read() ?? [0, new Uint8Array(0)];
      taken.push([id, out.length, out[0] ?? 0]);
      return "timed-out";
    });
    m.tell({ ring, ringOnly: true });
    for (let id = 1; id <= 9; id++) m.tell({ id, job: Uint8Array.of(id + 40) });
    expect(wait).toHaveBeenCalled();
    for (let r = read(); r; r = read()) taken.push([r[0], r[1].length, r[1][0] ?? 0]);
    expect(taken).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9].map((id) => [id, 400, id + 40]));
    expect(m.posted.filter((p) => "id" in (p as object))).toEqual([]);
  });

  it("go as a message where the ring could never take one", async () => {
    const ring = ringBuffer(1024);
    const m = maker("ngfxe-xlat-maker-0", () => new Uint8Array(2048));
    await m.runs;
    const wait = vi.spyOn(Atomics, "wait");
    m.tell({ ring, ringOnly: true });
    m.tell({ id: 3, job: Uint8Array.of(1) });
    expect(ringLongest(ring)).toBe(504);
    expect(wait).not.toHaveBeenCalled();
    expect(m.posted).toContainEqual({ id: 3, out: new Uint8Array(2048) });
  });
});
