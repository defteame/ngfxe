// SPDX-License-Identifier: MPL-2.0
// The maker's ring (src/maker-ring.ts): answers written by one side come out of the other whole and in order, across
// the ring's end; a ring with no room refuses an answer rather than overwrite one not read. And when the pool shares a
// ring with its makers (src/maker.ts): only where the scope is cross-origin isolated, and not when asked not to
// (`?xlatring=off`); and the makers' time making, summed as each last reported it. And each channel's makings apart:
// the same id in flight on two channels, each answer — through the ring, as a message, or lost — taken by its own
// channel's `take` alone; a channel opened for every executor, two of one guest included, and never given twice; and
// an executor made again on the worker (a phone restarted) taking none of its predecessor's answers, closed with it.

import { afterEach, describe, expect, it } from "vitest";

import { canShare } from "../src/can-share.ts";
import { useMaker } from "../src/maker.ts";
import { ringBuffer, ringReader, ringWriter } from "../src/maker-ring.ts";

/** A pseudo-random answer of `n` bytes, its bytes from `seed`. */
function answer(n: number, seed: number): Uint8Array {
  const out = new Uint8Array(n);
  let x = seed * 2654435761 + 1;
  for (let i = 0; i < n; i++) {
    x = (x * 1103515245 + 12345) >>> 0;
    out[i] = x >>> 24;
  }
  return out;
}

describe("the maker's ring", () => {
  it("hands every answer over whole and in order, across its end, many times round", () => {
    const sab = ringBuffer(4096);
    const write = ringWriter(sab);
    const read = ringReader(sab);
    let next = 0;
    let taken = 0;
    const sent: Uint8Array[] = [];
    for (let round = 0; round < 2000; round++) {
      // write until the ring refuses, then read a few
      const n = (round * 37) % 900;
      const a = answer(n, next);
      if (write(next, a)) {
        sent[next] = a;
        next++;
      }
      for (let k = 0; k < round % 3; k++) {
        const r = read();
        if (!r) break;
        expect(r[0]).toBe(taken);
        expect(r[1]).toEqual(sent[taken]);
        taken++;
      }
    }
    for (;;) {
      const r = read();
      if (!r) break;
      expect(r[0]).toBe(taken);
      expect(r[1]).toEqual(sent[taken]);
      taken++;
    }
    expect(taken).toBe(next);
    expect(next).toBeGreaterThan(500);
  });

  it("refuses an answer it has no room for, and takes it once the reader has made room", () => {
    const sab = ringBuffer(1024);
    const write = ringWriter(sab);
    const read = ringReader(sab);
    expect(write(1, answer(600, 1))).toBe(true);
    expect(write(2, answer(600, 2))).toBe(false);
    expect(read()?.[0]).toBe(1);
    expect(read()).toBeUndefined();
    // room after the reader's place, then from the start again before it
    expect(write(2, answer(400, 2))).toBe(true);
    expect(write(3, answer(500, 3))).toBe(true);
    expect(read()?.[1]).toEqual(answer(400, 2));
    expect(read()?.[1]).toEqual(answer(500, 3));
    expect(read()).toBeUndefined();
    // larger than the ring: never
    expect(write(4, answer(2000, 4))).toBe(false);
  });
});

/** A maker's worker as the pool sees it: what was posted to it. */
class FakeWorker {
  posted: unknown[] = [];
  onmessage: ((ev: MessageEvent) => void) | null = null;
  onerror: ((ev: ErrorEvent) => void) | null = null;
  postMessage(m: unknown): void {
    this.posted.push(m);
  }
}

describe("the pool's answers: through the ring or as messages", () => {
  const g = globalThis as { crossOriginIsolated?: boolean; ngfxeXlatMaker?: unknown };
  const was = g.crossOriginIsolated;
  afterEach(() => {
    if (was === undefined) delete g.crossOriginIsolated;
    else g.crossOriginIsolated = was;
    delete g.ngfxeXlatMaker;
  });

  it("shares memory only where the scope is cross-origin isolated", () => {
    expect(canShare({ crossOriginIsolated: true, SharedArrayBuffer })).toBe(true);
    expect(canShare({ crossOriginIsolated: false, SharedArrayBuffer })).toBe(false);
    expect(canShare({ SharedArrayBuffer })).toBe(false);
    expect(canShare({ crossOriginIsolated: true })).toBe(false);
  });

  it("an isolated scope hands each maker a ring first; not isolated, or asked not to, messages", () => {
    const pool = (ring?: boolean) => {
      const w = new FakeWorker();
      const hook = useMaker([w as unknown as Worker], ring === undefined ? {} : { ring });
      return { w, hook };
    };
    g.crossOriginIsolated = true;
    const shared = pool();
    expect(shared.hook.ring).toBe(true);
    expect(shared.w.posted).toHaveLength(1);
    expect((shared.w.posted[0] as { ring?: unknown }).ring).toBeInstanceOf(SharedArrayBuffer);
    // an answer the maker wrote into the ring is taken within the slice: nothing waits on the loop for it
    const ring = (shared.w.posted[0] as { ring: SharedArrayBuffer }).ring;
    expect(shared.hook.post(7, new Uint8Array([1, 2, 3]))).toBe(true);
    expect(shared.hook.waiting).toBe(0);
    // the maker answers under the number the hook gave the making
    const n = (shared.w.posted[1] as { id: number }).id;
    expect(ringWriter(ring)(n, new Uint8Array([9, 9]))).toBe(true);
    expect(shared.hook.take()).toEqual([7, new Uint8Array([9, 9])]);
    expect(shared.hook.answers).toEqual({ ring: 1, messages: 0 });
    const asked = pool(false);
    expect(asked.hook.ring).toBe(false);
    expect(asked.w.posted).toHaveLength(0);
    g.crossOriginIsolated = false;
    const plain = pool();
    expect(plain.hook.ring).toBe(false);
    expect(plain.w.posted).toHaveLength(0);
    // as messages: the making waits on the loop until its answer comes
    expect(plain.hook.post(8, new Uint8Array([4]))).toBe(true);
    expect(plain.hook.waiting).toBe(1);
    const m = (plain.w.posted[0] as { id: number }).id;
    plain.w.onmessage?.({ data: { id: m, out: new Uint8Array([5]) } } as MessageEvent);
    expect(plain.hook.take()).toEqual([8, new Uint8Array([5])]);
    expect(plain.hook.answers).toEqual({ ring: 0, messages: 1 });
  });

  it("sums the makers' time making as each last reported it, an answer or not", () => {
    const a = new FakeWorker();
    const b = new FakeWorker();
    const hook = useMaker([a as unknown as Worker, b as unknown as Worker], { ring: false });
    expect(hook.busyMs).toBe(0);
    a.onmessage?.({ data: { busy: 12.5, made: 3 } } as MessageEvent);
    b.onmessage?.({ data: { busy: 4, made: 1 } } as MessageEvent);
    expect(hook.busyMs).toBe(16.5);
    // a later report replaces the maker's own; no answer is taken from it
    a.onmessage?.({ data: { busy: 20, made: 5 } } as MessageEvent);
    expect(hook.busyMs).toBe(24);
    expect(hook.take()).toBeUndefined();
  });

  it("keeps each channel's makings apart: the same id on two channels, each answer to its own channel's take", () => {
    const DSP = 1;
    const MCU = 0x41;
    for (const isolated of [true, false]) {
      g.crossOriginIsolated = isolated;
      const a = new FakeWorker();
      const b = new FakeWorker();
      const hook = useMaker([a as unknown as Worker, b as unknown as Worker]);
      expect(hook.ring).toBe(isolated);
      const rings = isolated ? [a, b].map((w) => ringWriter((w.posted[0] as { ring: SharedArrayBuffer }).ring)) : [];
      // id 1 in flight for both guests, then id 2 for each: the pool spreads them over the two makers
      expect(hook.post(1, new Uint8Array([10]), DSP)).toBe(true);
      expect(hook.post(1, new Uint8Array([20]), MCU)).toBe(true);
      expect(hook.post(2, new Uint8Array([11]), DSP)).toBe(true);
      expect(hook.post(2, new Uint8Array([21]), MCU)).toBe(true);
      const jobs = [a, b].flatMap((w, k) =>
        w.posted
          .filter((x): x is { id: number; job: Uint8Array } => typeof (x as { id?: unknown }).id === "number")
          .map((x) => ({ k, n: x.id, first: x.job[0] })),
      );
      expect(jobs).toHaveLength(4);
      expect(new Set(jobs.map((j) => j.n)).size).toBe(4);
      const workers = [a, b];
      const answer = (first: number, out: number[]) => {
        const j = jobs.find((x) => x.first === first);
        const write = j ? rings[j.k] : undefined;
        const w = j ? workers[j.k] : undefined;
        if (!j || !w) throw new Error("no such job");
        const bytes = new Uint8Array(out);
        if (write) expect(write(j.n, bytes)).toBe(true);
        else w.onmessage?.({ data: { id: j.n, out: bytes } } as MessageEvent);
      };
      // the MCU's answers first: the DSP's take sees none of them
      answer(20, [0x41, 1]);
      answer(21, [0x41, 2]);
      expect(hook.take(DSP)).toBeUndefined();
      answer(11, [1, 2]);
      expect(hook.take(DSP)).toEqual([2, new Uint8Array([1, 2])]);
      expect(hook.take(DSP)).toBeUndefined();
      expect(hook.take(MCU)).toEqual([1, new Uint8Array([0x41, 1])]);
      expect(hook.take(MCU)).toEqual([2, new Uint8Array([0x41, 2])]);
      expect(hook.take(MCU)).toBeUndefined();
      // a maker that stops answers what it held as lost, each to its own guest
      const held = jobs.find((x) => x.first === 10);
      const holder = held ? workers[held.k] : undefined;
      if (!holder) throw new Error("no such job");
      holder.onmessage?.({ data: { dead: true } } as MessageEvent);
      expect(hook.take(MCU)).toBeUndefined();
      expect(hook.take(DSP)).toEqual([1, null]);
      expect(hook.answers).toEqual(isolated ? { ring: 3, messages: 1 } : { ring: 0, messages: 4 });
      // a take with no tag takes any guest's
      expect(hook.post(3, new Uint8Array([30]), MCU)).toBe(true);
      const w = [a, b].find((x) => x.posted.some((p) => (p as { job?: Uint8Array }).job?.[0] === 30));
      const p = w?.posted.find((x) => (x as { job?: Uint8Array }).job?.[0] === 30) as { id: number };
      w?.onmessage?.({ data: { id: p.id, out: new Uint8Array([3]) } } as MessageEvent);
      expect(hook.take()).toEqual([3, new Uint8Array([3])]);
    }
  });

  it("opens a channel of its own for each executor, two of one guest too: neither takes the other's answers", () => {
    // two DSPs of one kind: one guest (tag 2), each dispatcher numbering its makings from 0
    const DSP = 2;
    for (const isolated of [true, false]) {
      g.crossOriginIsolated = isolated;
      const w = new FakeWorker();
      const hook = useMaker([w as unknown as Worker]);
      const write = isolated ? ringWriter((w.posted[0] as { ring: SharedArrayBuffer }).ring) : undefined;
      const c = hook.open(DSP);
      const a = hook.open(DSP);
      // apart from each other and from any bare tag, the guest's tag in the low byte; never given twice
      expect(c).not.toBe(a);
      expect([c & 0xff, a & 0xff]).toEqual([DSP, DSP]);
      expect(Math.min(c, a)).toBeGreaterThan(0xff);
      const more = Array.from({ length: 50 }, () => hook.open(DSP));
      expect(new Set([c, a, ...more]).size).toBe(52);
      // making 0 of each, other code at the same pc: the A-DSP's answered first
      expect(hook.post(0, new Uint8Array([0xc0]), c)).toBe(true);
      expect(hook.post(0, new Uint8Array([0xa0]), a)).toBe(true);
      const sent = w.posted.filter(
        (x): x is { id: number; job: Uint8Array } => (x as { job?: unknown }).job !== undefined,
      );
      const by = (first: number) => {
        const p = sent.find((x) => x.job[0] === first);
        if (!p) throw new Error("no such job");
        return p.id;
      };
      const answer = (n: number, out: number[]) => {
        const bytes = new Uint8Array(out);
        if (write) expect(write(n, bytes)).toBe(true);
        else w.onmessage?.({ data: { id: n, out: bytes } } as MessageEvent);
      };
      answer(by(0xa0), [0xa1]);
      expect(hook.take(c)).toBeUndefined();
      answer(by(0xc0), [0xc1]);
      expect(hook.take(c)).toEqual([0, new Uint8Array([0xc1])]);
      expect(hook.take(c)).toBeUndefined();
      expect(hook.take(a)).toEqual([0, new Uint8Array([0xa1])]);
      expect(hook.take(a)).toBeUndefined();
      // the guest's bare tag is no channel: it takes nothing of theirs
      expect(hook.post(1, new Uint8Array([0xc2]), c)).toBe(true);
      const n = w.posted.filter((x) => (x as { job?: unknown }).job !== undefined).length;
      const last = w.posted.filter((x): x is { id: number } => (x as { job?: unknown }).job !== undefined)[n - 1];
      answer(last?.id ?? -1, [0xc3]);
      expect(hook.take(DSP)).toBeUndefined();
      expect(hook.take(c)).toEqual([1, new Uint8Array([0xc3])]);
    }
  });

  it("takes none of an executor's answers for the one made after it: those still to come dropped as it closed", () => {
    const DSP = 1;
    for (const isolated of [true, false]) {
      g.crossOriginIsolated = isolated;
      const w = new FakeWorker();
      const hook = useMaker([w as unknown as Worker]);
      const write = isolated ? ringWriter((w.posted[0] as { ring: SharedArrayBuffer }).ring) : undefined;
      const answer = (n: number, out: number[]) => {
        const bytes = new Uint8Array(out);
        if (write) expect(write(n, bytes)).toBe(true);
        else w.onmessage?.({ data: { id: n, out: bytes } } as MessageEvent);
      };
      // the phone before: its makings 0 to 2 with the maker as it closes (restarted, a snapshot restored)
      const before = hook.open(DSP);
      for (let i = 0; i < 3; i++) expect(hook.post(i, new Uint8Array([0xb0 + i]), before)).toBe(true);
      hook.close(before);
      // the phone after: its makings numbered from 0 again, other code at the same places
      const after = hook.open(DSP);
      expect(after).not.toBe(before);
      expect(hook.post(0, new Uint8Array([0xa0]), after)).toBe(true);
      expect(hook.post(1, new Uint8Array([0xa1]), after)).toBe(true);
      // the maker answers in its order, the phone before's first
      const sent = w.posted.filter(
        (x): x is { id: number; job: Uint8Array } => (x as { job?: unknown }).job !== undefined,
      );
      expect(sent).toHaveLength(5);
      for (const p of sent) answer(p.id, [(p.job[0] ?? 0) + 1]);
      // the phone after takes its own answers alone; the ones before are dropped, not kept for any take
      expect(hook.take(after)).toEqual([0, new Uint8Array([0xa1])]);
      expect(hook.take(after)).toEqual([1, new Uint8Array([0xa2])]);
      expect(hook.take(after)).toBeUndefined();
      expect(hook.take(before)).toBeUndefined();
      expect(hook.take()).toBeUndefined();
      expect(hook.waiting).toBe(0);
    }
  });
});
