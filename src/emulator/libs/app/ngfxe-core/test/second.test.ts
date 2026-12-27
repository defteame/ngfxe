// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import { ringWriter } from "../src/maker-ring.ts";
import type { XlatMaker } from "../src/maker.ts";
import { FarEnd, NearEnd, ownMaker, runSecondWorker, secondCore, type SecondStart } from "../src/second.ts";

/** `x`, which is there. */
function must<T>(x: T | null | undefined): T {
  if (x === null || x === undefined) throw new Error("it is not there");
  return x;
}

/** The machine's module, compiled: the shortest there is. */
const MODULE = new WebAssembly.Module(Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0));

/** A page's worker scope with `cores` processor cores, isolated or not, and the workers it started. */
function scope(cores: number, isolated = true): { sent: SecondStart[]; spawn: () => Worker } {
  const sent: SecondStart[] = [];
  class Fake {
    onerror: (() => void) | null = null;
    postMessage(start: SecondStart): void {
      sent.push(start);
    }
  }
  vi.stubGlobal("Worker", Fake);
  vi.stubGlobal("crossOriginIsolated", isolated);
  vi.stubGlobal("navigator", { hardwareConcurrency: cores });
  return { sent, spawn: () => new Fake() as unknown as Worker };
}

/** The header's words that count the words put on the ring and taken off it. */
const TAIL = 6;
const HEAD = 7;
/** Those that say the second worker runs no more, and that it runs. */
const GONE = 12;
const READY = 13;

/** The second worker's end as its module has it: what it looks at and puts lies in that module's memory. */
class Far {
  readonly memory = new WebAssembly.Memory({ initial: 1 });
  readonly end: FarEnd;
  constructor(sab: SharedArrayBuffer) {
    this.end = new FarEnd(sab, this.memory);
  }
  look(out: Uint32Array): void {
    this.end.look(AT);
    out.set(new Uint32Array(this.memory.buffer, AT, 4));
  }
  put(words: Uint32Array): number {
    new Uint32Array(this.memory.buffer, AT, words.length).set(words);
    return this.end.put(AT, words.length);
  }
  order(): Uint8Array {
    return this.end.order();
  }
  body(b: Uint8Array): void {
    this.end.body(b);
  }
  rest(what: number, step: number): void {
    this.end.rest(what, step);
  }
}
const AT = 64;

/** Both ends of a line whose second worker runs, its header, and what makes that worker be gone. */
function line(): { near: NearEnd; far: Far; h: Int32Array; end: () => void } {
  const { sent, spawn } = scope(8);
  const hook = secondCore(spawn);
  expect(hook?.near(MODULE)).toBeUndefined();
  const { sab } = must(sent[0]);
  const h = new Int32Array(sab);
  h[READY] = 1;
  return { near: must(hook?.near(MODULE)), far: new Far(sab), h, end: () => (h[GONE] = 1) };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("the second worker", () => {
  it("is started once, when a phone first asks, and lent to one phone at a time", () => {
    const { sent, spawn } = scope(4);
    const hook = must(secondCore(spawn));
    expect(sent.length).toBe(0);
    expect(hook.near(MODULE)).toBeUndefined();
    expect(hook.near(MODULE)).toBeUndefined();
    expect(sent.length).toBe(1);
    new Int32Array(must(sent[0]).sab)[READY] = 1;
    const one = hook.near(MODULE);
    expect(one).toBeInstanceOf(NearEnd);
    expect(hook.near(MODULE)).toBeUndefined();
    must(one).close();
    expect(hook.near(MODULE)).toBeInstanceOf(NearEnd);
    expect(sent.length).toBe(1);
  });

  it("runs the module it is handed, and loads none: the browser would hand it every compiled copy to keep", async () => {
    const { sent, spawn } = scope(4);
    must(secondCore(spawn)).near(MODULE);
    const start = must(sent[0]);
    expect(start.module).toBe(MODULE);

    const far = {} as { onmessage: (ev: { data: SecondStart }) => Promise<void> };
    vi.stubGlobal("self", far);
    const load = vi.fn();
    vi.stubGlobal("fetch", load);
    const ran: unknown[] = [];
    const glue = {
      default: (given: unknown) => {
        ran.push(given);
        return Promise.resolve({ memory: new WebAssembly.Memory({ initial: 1 }) });
      },
      second_serve: (end: FarEnd) => {
        expect(end).toBeInstanceOf(FarEnd);
        ran.push(new Int32Array(start.sab)[READY]);
        return false;
      },
    };
    runSecondWorker(glue, () => {
      throw new Error("no maker here");
    });
    await far.onmessage({ data: start });
    expect(ran).toEqual([{ module_or_path: MODULE }, 1]);
    expect(load).not.toHaveBeenCalled();
    expect(new Int32Array(start.sab)[GONE]).toBe(1);
  });

  it("is not there without shared memory, nor on a computer with few processor cores", () => {
    expect(secondCore(scope(8, false).spawn)).toBeNull();
    expect(secondCore(scope(3).spawn)).toBeNull();
    expect(secondCore(scope(4).spawn)).not.toBeNull();
  });
});

describe("its own maker", () => {
  /** A maker's worker that keeps what it is sent; `say` is its message. */
  class Maker extends EventTarget {
    sent: { ring?: SharedArrayBuffer; ringOnly?: boolean; warm?: number }[] = [];
    postMessage(m: object): void {
      this.sent.push(m);
    }
  }

  it("is waited for until it runs, and tells of a warm module in the ring", async () => {
    scope(8);
    const w = new Maker();
    let runs = false;
    const started = ownMaker(() => w as unknown as Worker).then(() => (runs = true));
    await Promise.resolve();
    expect(runs).toBe(false);
    // asked before it has the ring, so its answer is a message
    expect(w.sent.map((m) => (m.ring ? "ring" : "warm"))).toEqual(["warm", "ring"]);
    expect(must(w.sent[1]).ringOnly).toBe(true);
    w.dispatchEvent(new Event("message"));
    await started;

    const hook = (globalThis as unknown as { ngfxeXlatMaker: XlatMaker }).ngfxeXlatMaker;
    const [a, b] = [hook.open(1), hook.open(2)];
    expect(hook.warm(7, new Uint8Array(8), a)).toBe(true);
    expect(hook.post(9, new Uint8Array(8), b)).toBe(true);
    const [warm, made] = w.sent.slice(2) as [{ warm: number }, { id: number }];
    const write = ringWriter(must(must(w.sent[1]).ring));
    expect(hook.warmed(a)).toBeUndefined();
    write(made.id, Uint8Array.of(1, 2));
    write(warm.warm, new Uint8Array(0));
    // no module comes with it: the worker compiles the bytes it kept
    expect(hook.warmed(b)).toBeUndefined();
    expect(hook.warmed(a)).toEqual([7, null]);
    expect(hook.take(b)).toEqual([9, Uint8Array.of(1, 2)]);
  });

  it("is done without where it cannot start", async () => {
    scope(8);
    await ownMaker(() => {
      throw new Error("no worker here");
    });
  });
});

describe("the line", () => {
  it("carries an order and a state whole", () => {
    const { near, far } = line();
    const look = new Uint32Array(4);
    far.look(look);
    expect(look[3]).toBe(0);
    near.order(Uint8Array.of(1, 2, 3));
    far.look(look);
    expect(look[3]).toBe(1);
    expect([...far.order()]).toEqual([1, 2, 3]);
    far.body(Uint8Array.of(9, 8));
    expect([...near.body()]).toEqual([9, 8]);
  });

  it("has one buffer for all orders, and goes on in a memory that grew", () => {
    const { near, far } = line();
    near.order(Uint8Array.of(1, 2, 3));
    const one = far.order();
    near.order(Uint8Array.of(4, 5));
    // read by now: the module's glue copied it before the module went on
    expect([...one]).toEqual([1, 2, 3]);
    const two = far.order();
    expect([...two]).toEqual([4, 5]);
    expect(two.buffer).toBe(one.buffer);

    const words = Uint32Array.of(1, 2, 3, 4, 5, 6);
    expect(far.put(words)).toBe(6);
    far.memory.grow(1);
    expect(far.put(words)).toBe(6);
    near.passed(7, 8);
    const look = new Uint32Array(4);
    far.look(look);
    expect([...look]).toEqual([7, 8, 0, 0]);
    const out = new Uint32Array(12);
    expect(near.take(out, false)).toBe(12);
    expect([...out]).toEqual([...words, ...words]);
  });

  it("brings what a second worker left before it was gone, then nothing, and waits for no more", () => {
    const { near, far, end } = line();
    far.body(Uint8Array.of(9, 8));
    far.put(Uint32Array.of(1, 2, 3, 4, 5, 6));
    end();
    expect([...near.body()]).toEqual([9, 8]);
    expect(near.body().length).toBe(0);
    const out = new Uint32Array(6);
    expect(near.take(out, true)).toBe(6);
    expect(near.take(out, true)).toBe(0);
    near.order(Uint8Array.of(1));
    near.order(Uint8Array.of(2));
  });

  it("carries words in order past the ring's end, and takes no more than there is room for", () => {
    const { near, far } = line();
    let put = 0;
    let took = 0;
    const out = new Uint32Array(1000);
    for (let round = 0; round < 400; round++) {
      const words = Uint32Array.from({ length: 6 * 170 }, (_, i) => put + i);
      put += far.put(words);
      if (round % 3 !== 0) continue;
      const n = near.take(out, false);
      for (let i = 0; i < n; i++) expect(out[i]).toBe(took + i);
      took += n;
    }
    // it filled on the way: whole items only
    expect(put).toBeLessThan(400 * 6 * 170);
    expect(put % 6).toBe(0);
    expect(put - took).toBeGreaterThan(90_000);
  });

  it.each([
    ["the words put", 6 * 900, 6 * 7],
    ["the words taken", 6 * 7, 6 * 900],
    ["both", 6 * 900, 6 * 900],
  ])("carries words in order where the counts of its words begin again, in the midst of %s", (_, puts, takes) => {
    const { near, far, h } = line();
    // whole rings, as many as the header's words hold: src/second.ts's `TURN`
    const turn = (6 << 14) << 14;
    h[TAIL] = h[HEAD] = turn - 6 * 1000;
    const out = new Uint32Array(takes);
    let put = 0;
    let took = 0;
    while (took < 6 * 40_000) {
      while (put - took < 6 * 3000) put += far.put(Uint32Array.from({ length: puts }, (_, i) => put + i));
      for (let n = 1; n > 0;) {
        n = near.take(out, false);
        expect(out.subarray(0, n)).toEqual(Uint32Array.from({ length: n }, (_, i) => took + i));
        took += n;
      }
      expect(took).toBe(put);
    }
    expect(h[TAIL]).toBe(put - 6 * 1000);
    expect(h[HEAD]).toBe(h[TAIL]);
  });

  it("tells the second worker what the machine took and passed", () => {
    const { near, far } = line();
    near.passed(7, 0xffff_fff0);
    const look = new Uint32Array(4);
    far.look(look);
    expect([...look]).toEqual([7, 0xffff_fff0, 0, 0]);
  });

  it("rings what the second worker sleeps on, before its node is made and after", () => {
    const { near, far } = line();
    const rung: number[] = [];
    const slept: number[] = [];
    let then = (): void => undefined;
    vi.spyOn(Atomics, "notify").mockImplementation((_, k) => rung.push(k));
    vi.spyOn(Atomics, "wait").mockImplementation((_: unknown, k: number) => {
      slept.push(k);
      then();
      return "ok";
    });
    then = () => near.order(Uint8Array.of(5));
    expect([...far.order()]).toEqual([5]);
    expect(rung).toContain(slept[0]);
    // FOR_STEP, FOR_ORDER: src/second.ts
    for (const [what, wake] of [
      [2, () => near.passed(1, 1)],
      [1, () => near.order(Uint8Array.of(6))],
    ] as const) {
      rung.length = slept.length = 0;
      then = wake;
      far.rest(what, 1);
      expect(slept.length).toBe(1);
      expect(rung).toContain(slept[0]);
      near.passed(0, 0);
    }
  });

  it("lets the second worker sleep through what is of no use to it", () => {
    const { near, far } = line();
    const rung: number[] = [];
    let slept = 0;
    let then = (): void => undefined;
    vi.spyOn(Atomics, "notify").mockImplementation((_, k) => rung.push(k));
    vi.spyOn(Atomics, "wait").mockImplementation(() => {
      slept += 1;
      then();
      return "ok";
    });
    const out = new Uint32Array(6);
    // the step it needs lies past the words' end
    near.passed(0, 0xffff_ff00);
    then = () => {
      near.passed(3, 0xffff_fff0);
      near.take(out, false);
      expect(rung).toEqual([]);
      near.passed(3, 0x10);
      expect(rung.length).toBe(1);
    };
    far.rest(2, 0x10);
    expect(slept).toBe(1);
    // passed by now: no sleep at all
    far.rest(2, 0xffff_fff8);
    expect(slept).toBe(1);
    // the ring full: room wakes it, a step doesn't
    for (let n = 1; n > 0;) n = far.put(new Uint32Array(6 * 1024));
    rung.length = 0;
    then = () => {
      near.passed(4, 0x1000);
      expect(rung).toEqual([]);
      near.take(out, false);
      expect(rung.length).toBe(1);
    };
    far.rest(3, 0);
    expect(slept).toBe(2);
    // nothing to do: only an order
    rung.length = 0;
    then = () => {
      near.passed(5, 0x2000);
      near.take(out, false);
      expect(rung).toEqual([]);
    };
    far.rest(1, 0);
    expect(slept).toBe(3);
  });
});
