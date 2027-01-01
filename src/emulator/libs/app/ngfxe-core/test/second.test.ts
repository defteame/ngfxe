// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import { ringWriter } from "../src/maker-ring.ts";
import type { XlatMaker } from "../src/maker.ts";
import {
  FarEnd,
  NearEnd,
  ownMaker,
  partsOf,
  PIECES,
  runSecondWorker,
  secondCore,
  SHORT,
  type SecondHeld,
  type SecondStart,
  type SecondWays,
  type Threads,
  watchSecond,
} from "../src/second.ts";
import { Cores, type Why } from "../src/second-cores.ts";
import { workerConfig } from "../src/worker/config.ts";
import { installLocks } from "./locks.ts";

/** `x`, which is there. */
function must<T>(x: T | null | undefined): T {
  if (x === null || x === undefined) throw new Error("it is not there");
  return x;
}

/** The machine's module, compiled: the shortest there is. */
const MODULE = new WebAssembly.Module(Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0));

/** A page's worker scope with `cores` processor cores, isolated or not, the workers it started, what ended one, and what
 *  it told its page. */
function scope(
  cores: number,
  isolated = true,
): { sent: SecondStart[]; spawn: () => Worker; ended: ReturnType<typeof vi.fn>; said: SecondHeld[] } {
  const sent: SecondStart[] = [];
  const ended = vi.fn();
  class Fake {
    onerror: (() => void) | null = null;
    readonly terminate = ended;
    postMessage(start: SecondStart): void {
      sent.push(start);
    }
  }
  vi.stubGlobal("Worker", Fake);
  vi.stubGlobal("crossOriginIsolated", isolated);
  vi.stubGlobal("navigator", { hardwareConcurrency: cores });
  const said: SecondHeld[] = [];
  vi.stubGlobal("postMessage", (x: SecondHeld) => said.push(x));
  return { sent, spawn: () => new Fake() as unknown as Worker, ended, said };
}

/** The header's words that count the orders handed over and taken, and the last one's length. */
const ASKED = 0;
const GOT = 1;
const ORDER_LEN = 2;
/** Those that count the words put on the ring and taken off it. */
const TAIL = 6;
const HEAD = 7;
/** Those that say the second worker runs no more, and that it runs. */
const GONE = 12;
const READY = 13;
/** The latter where the second worker holds its lock. */
const HOLDS = 2;
/** The page's word for it, and that it watches. */
const WATCHED = 15;
const WATCHES = 1;
/** That which moves with all the second worker does. */
const ALIVE = 32;

/** The second worker's end as its module has it: what it looks at and puts lies in that module's memory. */
class Far {
  readonly memory = new WebAssembly.Memory({ initial: 1 });
  readonly end: FarEnd;
  constructor(sab: SharedArrayBuffer) {
    this.end = new FarEnd(sab, this.memory, 1);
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
  /** From an odd address, as a module's bytes may lie. */
  save(b: Uint8Array): void {
    new Uint8Array(this.memory.buffer, AT + 1, b.length).set(b);
    this.end.save(AT + 1, b.length);
  }
  rest(what: number, step: number): void {
    this.end.rest(what, step);
  }
}
const AT = 64;

/** Both ends of a line whose second worker runs, its header, and what makes that worker be gone. */
function line(ways?: SecondWays): {
  near: NearEnd;
  far: Far;
  h: Int32Array;
  end: () => void;
  ended: ReturnType<typeof vi.fn>;
  again: () => NearEnd | undefined;
  sent: SecondStart[];
} {
  const { sent, spawn, ended } = scope(8);
  const hook = secondCore(spawn, ways);
  expect(hook?.near(MODULE)).toBeUndefined();
  const { sab } = must(sent[0]);
  const h = new Int32Array(sab);
  h[READY] = 1;
  const near = must(hook?.near(MODULE));
  return { near, far: new Far(sab), h, end: () => (h[GONE] = 1), ended, again: () => hook?.near(MODULE), sent };
}

/** The machine's worker sleeps without anything to wake it, `each` at every sleep. One without an end fails. */
function sleeps(each: (n: number) => void = () => undefined): { n: number } {
  const slept = { n: 0 };
  vi.spyOn(Atomics, "wait").mockImplementation(() => {
    slept.n += 1;
    if (slept.n > 5000) throw new Error("the machine's worker waits for good");
    each(slept.n);
    return "timed-out";
  });
  return slept;
}

/** The machine's three waits, each for a second worker that has nothing on the line for it. */
const WAITS: [string, (near: NearEnd) => number][] = [
  ["what the DSP did", (near) => near.take(new Uint32Array(6), true)],
  ["its state", (near) => near.body().length],
  [
    "an order to be taken",
    (near) => {
      near.order(Uint8Array.of(1));
      near.order(Uint8Array.of(2));
      return 0;
    },
  ],
];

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

  it.each([
    ["holds the lock it was named", true, HOLDS],
    ["says that it runs, where there are no locks", false, 1],
  ])(
    "runs the module it is handed and loads none, for a browser would hand it every copy; %s",
    async (_, locks, says) => {
      const { sent, spawn } = scope(4);
      if (locks) installLocks();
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
          const h = new Int32Array(start.sab);
          // it runs once it asks for its first order, and hears a try from then on
          ran.push(h[READY]);
          h[ASKED] = 1;
          expect(end.order().length).toBe(0);
          ran.push(h[READY]);
          return false;
        },
      };
      runSecondWorker(glue, () => {
        throw new Error("no maker here");
      });
      await far.onmessage({ data: start });
      expect(ran).toEqual([{ module_or_path: MODULE }, 0, says]);
      expect(load).not.toHaveBeenCalled();
      // as long as it lives, whether it serves or not
      if (locks) expect((await navigator.locks.query()).held?.map((l) => l.name)).toEqual([start.lock]);
      expect(new Int32Array(start.sab)[GONE]).toBe(1);
    },
  );

  it("is not there without shared memory, nor on a computer with few processor cores", () => {
    expect(secondCore(scope(8, false).spawn)).toBeNull();
    expect(secondCore(scope(3).spawn)).toBeNull();
    expect(secondCore(scope(4).spawn)).not.toBeNull();
  });
});

describe("its own maker", () => {
  /** A maker's worker that keeps what it is sent; `say` is its message. */
  class Maker extends EventTarget {
    readonly #modules: boolean;
    constructor(modules = true) {
      super();
      this.#modules = modules;
    }
    sent: { module?: unknown; ring?: SharedArrayBuffer; ringOnly?: boolean; warm?: number }[] = [];
    postMessage(m: { module?: unknown }): void {
      if (m.module && !this.#modules) throw new DOMException("no module goes by a message", "DataCloneError");
      this.sent.push(m);
    }
  }

  it("is waited for until it runs, and tells of a warm module in the ring", async () => {
    scope(8);
    const w = new Maker();
    let runs = false;
    const started = ownMaker(() => w as unknown as Worker, MODULE).then(() => (runs = true));
    await Promise.resolve();
    expect(runs).toBe(false);
    // its module first; asked before it has the ring, so its answer is a message
    expect(w.sent.map((m) => (m.ring ? "ring" : m.module ? "module" : "warm"))).toEqual(["module", "warm", "ring"]);
    expect(must(w.sent[0]).module).toBe(MODULE);
    expect(must(w.sent[2]).ringOnly).toBe(true);
    w.dispatchEvent(new Event("message"));
    await started;

    const hook = (globalThis as unknown as { ngfxeXlatMaker: XlatMaker }).ngfxeXlatMaker;
    const [a, b] = [hook.open(1), hook.open(2)];
    expect(hook.warm(7, new Uint8Array(8), a)).toBe(true);
    expect(hook.post(9, new Uint8Array(8), b)).toBe(true);
    const [warm, made] = w.sent.slice(3) as [{ warm: number }, { id: number }];
    const write = ringWriter(must(must(w.sent[2]).ring));
    expect(hook.warmed(a)).toBeUndefined();
    write(made.id, Uint8Array.of(1, 2));
    write(warm.warm, new Uint8Array(0));
    // no module comes with it: the worker compiles the bytes it kept
    expect(hook.warmed(b)).toBeUndefined();
    expect(hook.warmed(a)).toEqual([7, null]);
    expect(hook.take(b)).toEqual([9, Uint8Array.of(1, 2)]);
  });

  it("loads the module itself where the browser cannot send one", () => {
    scope(8);
    const w = new Maker(false);
    void ownMaker(() => w as unknown as Worker, MODULE);
    expect(w.sent[0]).toEqual({ module: null });
    expect(w.sent).toHaveLength(3);
  });

  it("is done without where it cannot start", async () => {
    scope(8);
    await ownMaker(() => {
      throw new Error("no worker here");
    }, MODULE);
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

  it("carries an order as long as its place at once, beside a state", () => {
    const { near, far } = line({ orders: PIECES });
    const long = Uint8Array.from({ length: PIECES }, (_, i) => i % 251);
    far.body(Uint8Array.of(9, 8));
    near.order(long);
    expect(Buffer.compare(far.order(), long)).toBe(0);
    expect([...near.body()]).toEqual([9, 8]);
  });

  it("carries a longer order in parts, each once the one before is taken", () => {
    const { near, h } = line({ orders: 4 });
    const parts: number[][] = [];
    const take = () => {
      parts.push([...new Uint8Array(h.buffer, h.buffer.byteLength - 4)]);
      Atomics.add(h, GOT, 1);
    };
    vi.spyOn(Atomics, "wait").mockImplementation(() => {
      take();
      return "ok";
    });
    near.order(Uint8Array.of(1, 2, 3, 4, 5, 6, 7, 8, 9));
    take();
    expect(parts.map((p) => p.slice(0, 1))).toEqual([[1], [5], [9]]);
    expect(parts[1]).toEqual([5, 6, 7, 8]);
  });

  it("puts the parts of an order together again", () => {
    const { far, h } = line({ orders: 4 });
    const parts = [[1, 2, 3, 4], [5, 6, 7, 8], [9]];
    vi.spyOn(Atomics, "wait").mockImplementation(() => {
      new Uint8Array(h.buffer, h.buffer.byteLength - 4).set(must(parts.shift()));
      h[ORDER_LEN] = 9;
      Atomics.add(h, ASKED, 1);
      return "ok";
    });
    expect([...far.order()]).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(parts).toEqual([]);
  });

  it("keeps a state put by until it is taken, or until the DSP is home", () => {
    const { near, far, end } = line();
    expect([near.saved(), far.end.saves()]).toEqual([undefined, true]);
    far.save(Uint8Array.of(1, 2, 3));
    expect(far.end.saves()).toBe(false);
    expect(near.saved()).toEqual(Uint8Array.of(1, 2, 3));
    expect([near.saved(), far.end.saves()]).toEqual([undefined, true]);
    far.memory.grow(1);
    far.save(Uint8Array.of(4, 5));
    // one that comes home lies over it
    far.body(Uint8Array.of(9, 8));
    expect([...near.body()]).toEqual([9, 8]);
    expect([near.saved(), far.end.saves()]).toEqual([undefined, true]);
    // longer than its place
    far.end.save(0, (1 << 20) + 1);
    expect(far.end.saves()).toBe(true);
    // what a second worker that is gone left is there still
    far.save(Uint8Array.of(6));
    end();
    expect(near.body().length).toBe(0);
    expect(near.saved()).toEqual(Uint8Array.of(6));
  });

  it("shows how fast it is while it has nothing to do, and only when it is asked to", () => {
    const { far, h } = line();
    const [ASKED, TRY, TRIED, PACE, RAN] = [0, 18, 19, 20, 21];
    let slept = 0;
    vi.spyOn(Atomics, "wait").mockImplementation(() => {
      slept += 1;
      if (slept === 2) h[TRY] = 1;
      // where it is not told to end it ends by itself
      if (slept === 3)
        expect([h[TRIED], Number(h[PACE]) > 0, Number(h[RAN]) >= Number(h[PACE])]).toEqual([1, true, true]);
      if (slept === 4) h[ASKED] = Number(h[ASKED]) + 1;
      return "ok";
    });
    far.order();
    expect(slept).toBe(4);
    h[TRY] = 3;
    far.rest(3, 0);
    expect(h[TRIED]).toBe(1);
    far.rest(1, 0);
    expect(h[TRIED]).toBe(3);
  });

  it("lends each part a second worker of its own where a phone has several, and tells when a core is free", () => {
    const { sent, spawn } = scope(8);
    vi.spyOn(Cores.prototype, "lend").mockImplementation(() => ({ take: (hidden) => !hidden, leave: () => undefined }));
    const hook = must(secondCore(spawn, { parts: [0, 1] }));
    for (const part of [0, 1]) expect(hook.near(MODULE, part)).toBeUndefined();
    expect(sent.length).toBe(2);
    for (const { sab } of sent) new Int32Array(sab)[READY] = 1;
    const [a, b] = [must(hook.near(MODULE, 0)), must(hook.near(MODULE, 1))];
    expect(hook.near(MODULE, 1)).toBeUndefined();
    a.order(Uint8Array.of(1));
    expect(new Int32Array(must(sent[0]).sab)[0]).toBe(1);
    expect(new Int32Array(must(sent[1]).sab)[0]).toBe(0);
    expect([a.free(), b.free()]).toEqual([true, true]);
    // the page is in the background, by its word on the second one's line
    new Int32Array(must(sent[1]).sab)[17] = 1;
    expect([a.free(), b.free()]).toEqual([true, false]);
  });

  it("starts one for the modem's DSP alone, whatever the page asked for", () => {
    const asked = ["", " second=modem", " second=engine", " threads=2", " threads=3", " second=engine threads=3"];
    for (const words of asked) expect(partsOf(workerConfig(`ngfxe${words}`).second), words).toEqual([0]);
    expect(partsOf(workerConfig("ngfxe nosecond").second)).toEqual([]);
  });

  it("starts none for a part it is not to, on too small a computer, or again for a minute where no core was free", () => {
    const { sent, spawn } = scope(3);
    const none = vi.spyOn(Cores.prototype, "lend").mockReturnValue(undefined);
    const hook = must(secondCore(spawn, { parts: [1] }));
    expect(hook.near(MODULE, 0)).toBeUndefined();
    expect(sent.length).toBe(0);
    hook.near(MODULE, 1);
    new Int32Array(must(sent[0]).sab)[READY] = 1;
    for (let i = 0; i < 3; i++) expect(hook.near(MODULE, 1)).toBeUndefined();
    expect(none).toHaveBeenCalledTimes(1);
    const now = performance.now();
    vi.spyOn(performance, "now").mockReturnValue(now + 61_000);
    expect(hook.near(MODULE, 1)).toBeUndefined();
    expect(none).toHaveBeenCalledTimes(2);
    expect(secondCore(scope(2).spawn, { parts: [0, 1] })).toBeNull();
  });

  it("tells how many parts run beside the machine, and why no more", () => {
    const now = (): Threads => (globalThis as unknown as { ngfxeThreads: () => Threads }).ngfxeThreads();
    const { sent, spawn } = scope(8);
    const cores = { free: 0, why: "waits" as Why };
    vi.spyOn(Cores.prototype, "lend").mockReturnValue({ take: () => true, leave: () => undefined });
    vi.spyOn(Cores.prototype, "free", "get").mockImplementation(() => cores.free);
    vi.spyOn(Cores.prototype, "why", "get").mockImplementation(() => cores.why);
    const hook = must(secondCore(spawn, { parts: [0, 1] }));
    for (const part of [0, 1]) hook.near(MODULE, part);
    expect(now()).toEqual({ beside: 0, why: "waits" });
    for (const { sab } of sent) new Int32Array(sab)[READY] = 1;
    for (const part of [0, 1]) hook.near(MODULE, part);
    for (const [free, why] of [
      [1, "cores"],
      [1, "slower"],
      [2, ""],
    ] as const) {
      Object.assign(cores, { free, why });
      expect(now()).toEqual({ beside: free, why });
    }
    new Int32Array(must(sent[1]).sab)[GONE] = 1;
    expect(now()).toEqual({ beside: 1, why: "lost" });
    secondCore(scope(8, false).spawn, { parts: [0, 1] });
    expect(now()).toEqual({ beside: 0, why: "memory" });
    secondCore(scope(2).spawn, { parts: [0, 1] });
    expect(now()).toEqual({ beside: 0, why: "few" });
  });

  it.each([
    [2, [0]],
    [3, [0, 1]],
  ] as const)("runs %i threads where the page says so, whatever cores are free", (threads, lent) => {
    const { sent, spawn } = scope(2);
    const look = vi.spyOn(Cores.prototype, "lend");
    const hook = must(secondCore(spawn, { parts: [0, 1], threads }));
    for (const part of [0, 1]) hook.near(MODULE, part);
    for (const { sab } of sent) new Int32Array(sab)[READY] = 1;
    const ends = [0, 1].map((part) => hook.near(MODULE, part));
    expect([0, 1].filter((part) => ends[part] !== undefined)).toEqual(lent);
    expect(look).not.toHaveBeenCalled();
    expect((globalThis as unknown as { ngfxeThreads: () => Threads }).ngfxeThreads()).toEqual({
      beside: lent.length,
      why: "",
    });
    for (const part of lent) expect(must(ends[part]).free()).toBe(true);
    // in the background each comes home all the same
    for (const { sab } of sent) new Int32Array(sab)[17] = 1;
    for (const part of lent) expect(must(ends[part]).free()).toBe(false);
  });

  it.each([2, 3] as const)(
    "runs the one part of a phone that has no more, with %i threads on any computer",
    (threads) => {
      const { sent, spawn } = scope(2);
      const hook = must(secondCore(spawn, { threads }));
      hook.near(MODULE);
      new Int32Array(must(sent[0]).sab)[READY] = 1;
      expect(hook.near(MODULE)?.free()).toBe(true);
    },
  );

  it("runs the part the page named where it says two threads", () => {
    const { sent, spawn } = scope(8);
    const hook = must(secondCore(spawn, { parts: [1], threads: 2 }));
    for (const part of [0, 1]) hook.near(MODULE, part);
    expect(sent.length).toBe(1);
    new Int32Array(must(sent[0]).sab)[READY] = 1;
    expect([hook.near(MODULE, 0), hook.near(MODULE, 1)?.free()]).toEqual([undefined, true]);
  });

  it("gives a second worker up sooner where its phone can do without", () => {
    const { near, ended } = line({ sleeps: SHORT });
    const slept = sleeps();
    expect(near.take(new Uint32Array(6), true)).toBe(0);
    expect(slept.n).toBe(SHORT);
    expect(ended).toHaveBeenCalledTimes(1);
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

  it.each(WAITS)("gives up a second worker that ended without a word, waiting for %s", (_, waits) => {
    const { near, h, ended, again } = line();
    const slept = sleeps();
    expect(waits(near)).toBe(0);
    // ten seconds of its own sleep, then never again
    expect(slept.n).toBe(200);
    expect(h[GONE]).toBe(1);
    expect(ended).toHaveBeenCalledTimes(1);
    for (const [, more] of WAITS) expect(more(near)).toBe(0);
    expect(slept.n).toBe(200);
    near.close();
    expect(again()).toBeUndefined();
  });

  it.each(WAITS)("waits on for one that is silent but watched, until the page says it is gone, for %s", (_, waits) => {
    const { near, h, ended } = line();
    h[WATCHED] = WATCHES;
    const slept = sleeps((n) => {
      if (n === 3000) h[GONE] = 1;
    });
    expect(waits(near)).toBe(0);
    expect(slept.n).toBe(3000);
    expect(ended).not.toHaveBeenCalled();
  });

  it("gives one that stands still up at a phone's last order, watched or not, and the next phone has another", () => {
    const { near, h, ended, again, sent } = line({ sleeps: SHORT });
    h[WATCHED] = WATCHES;
    const slept = sleeps();
    near.order(Uint8Array.of(1));
    expect(near.last(Uint8Array.of(2))).toBe(false);
    expect(slept.n).toBe(SHORT);
    expect([h[GONE], ended.mock.calls.length]).toEqual([1, 1]);
    near.close();
    // the next one starts, and is lent once it runs
    expect(again()).toBeUndefined();
    expect(sent.length).toBe(2);
    const { sab } = must(sent[1]);
    expect(sab).not.toBe(must(sent[0]).sab);
    new Int32Array(sab)[READY] = 1;
    const next = must(again());
    next.order(Uint8Array.of(3));
    expect([...new Far(sab).order()]).toEqual([3]);
    expect([sent.length, ended.mock.calls.length]).toEqual([2, 1]);
  });

  it("hands the last order over without a wait where the one before is taken, and is lent again once that is too", () => {
    const { near, far, again } = line();
    const slept = sleeps();
    near.order(Uint8Array.of(1));
    far.order();
    expect(near.last(Uint8Array.of(2))).toBe(true);
    near.close();
    expect(again()).toBeUndefined();
    far.order();
    expect(again()).toBeInstanceOf(NearEnd);
    expect(slept.n).toBe(0);
  });

  it.each(WAITS)("waits on for one that is only slow, for %s", (_, waits) => {
    const { near, far, h, ended } = line();
    // a sign of life in every tenth second, for a quarter of an hour, then what was waited for
    const slept = sleeps((n) => {
      if (n % 199 === 0) far.look(new Uint32Array(4));
      if (n < 4000) return;
      far.put(Uint32Array.of(1, 2, 3, 4, 5, 6));
      far.body(Uint8Array.of(9));
      if (h[0] !== h[1]) far.order();
    });
    waits(near);
    expect(slept.n).toBe(4000);
    expect([h[GONE], ended.mock.calls.length]).toEqual([0, 0]);
  });

  it("has a sign of life in all the second worker does, its sleeps too", () => {
    const { near, far, h } = line();
    vi.spyOn(Atomics, "wait").mockReturnValue("timed-out");
    let was = h[ALIVE];
    const moved = (what: () => void): void => {
      what();
      expect(h[ALIVE]).not.toBe(was);
      was = h[ALIVE];
    };
    moved(() => far.look(new Uint32Array(4)));
    let naps = 0;
    vi.spyOn(Atomics, "wait").mockImplementation(() => {
      naps += 1;
      if (naps === 3) near.order(Uint8Array.of(1));
      return "timed-out";
    });
    const before = Number(h[ALIVE]);
    far.order();
    expect(Number(h[ALIVE]) - before).toBe(3);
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

describe("the page's watch over the second worker", () => {
  /** The core's worker as its page has it, and the messages its client hears. */
  function page() {
    const worker = new EventTarget() as Worker;
    watchSecond(worker);
    const heard: unknown[] = [];
    worker.addEventListener("message", (ev) => heard.push(ev.data));
    const say = (data: unknown) => worker.dispatchEvent(new MessageEvent("message", { data }));
    return { say, heard };
  }

  /** A second worker that holds the lock it was named, until it ends. */
  async function holding(lock: string): Promise<() => void> {
    let end: () => void = () => undefined;
    await new Promise<void>((held) => {
      void navigator.locks.request(lock, () => {
        held();
        return new Promise<void>((over) => (end = over));
      });
    });
    return end;
  }

  /** A few turns of the event loop: the locks' answers come on later ones. */
  const turns = async () => {
    for (let i = 0; i < 10; i++) await new Promise((ok) => setImmediate(ok));
  };

  /** A phone that asked for its second worker, which holds its lock and runs. */
  async function started() {
    const { sent, spawn, said, ended } = scope(8);
    installLocks();
    const hook = must(secondCore(spawn));
    expect(hook.near(MODULE)).toBeUndefined();
    const { sab, lock } = must(sent[0]);
    const h = new Int32Array(sab);
    const end = await holding(lock);
    h[READY] = HOLDS;
    return { hook, h, end, said, ended };
  }

  it("lends it once the page watches it, and tells the wait at once when it ends", async () => {
    const { hook, h, end, said, ended } = await started();
    const { say, heard } = page();
    expect(hook.near(MODULE)).toBeUndefined();
    expect(hook.near(MODULE)).toBeUndefined();
    expect(said.length).toBe(1);
    say(said[0]);
    await turns();
    expect([h[WATCHED], h[GONE]]).toEqual([WATCHES, 0]);
    const near = must(hook.near(MODULE));
    // the core's own messages go on to its client, this one does not
    say({ protocol: 1 });
    expect(heard).toEqual([{ protocol: 1 }]);
    await turns();
    expect(h[GONE]).toBe(0);

    const woken = vi.spyOn(Atomics, "notify");
    end();
    await turns();
    expect(h[GONE]).toBe(1);
    // whatever the machine's worker sleeps on
    expect(woken.mock.calls.map(([, k]) => k)).toEqual(expect.arrayContaining([TAIL, 1, 8]));
    const slept = sleeps();
    for (const [, waits] of WAITS) expect(waits(near)).toBe(0);
    expect(slept.n).toBe(0);
    expect(ended).not.toHaveBeenCalled();
    near.close();
    expect(hook.near(MODULE)).toBeUndefined();
  });

  it("never lends one that ended before that: the phone stays on its one thread", async () => {
    const { hook, h, end, said } = await started();
    end();
    await turns();
    expect(hook.near(MODULE)).toBeUndefined();
    page().say(said[0]);
    await turns();
    expect(h[GONE]).toBe(1);
    expect(hook.near(MODULE)).toBeUndefined();
  });

  it("goes by the silence where the page has no locks, or knows nothing of it", async () => {
    const { hook, h, said } = await started();
    expect(hook.near(MODULE)).toBeUndefined();
    vi.stubGlobal("navigator", { hardwareConcurrency: 8 });
    page().say(said[0]);
    await turns();
    expect([h[WATCHED] === 0, h[WATCHED] === WATCHES, h[GONE]]).toEqual([false, false, 0]);
    expect(hook.near(MODULE)).toBeDefined();

    const other = await started();
    expect(other.hook.near(MODULE)).toBeUndefined();
    const now = performance.now();
    vi.spyOn(performance, "now").mockReturnValue(now + 999);
    expect(other.hook.near(MODULE)).toBeUndefined();
    vi.spyOn(performance, "now").mockReturnValue(now + 1100);
    const near = must(other.hook.near(MODULE));
    const slept = sleeps();
    expect(near.take(new Uint32Array(6), true)).toBe(0);
    expect(slept.n).toBe(200);
  });
});
