// SPDX-License-Identifier: MPL-2.0
// A second worker that runs one of the phone's processors ahead (the 6230's audio DSP, `ngfxe-node-tiku`'s `line`):
// this module's memory is not shared, so the machine module instantiated again there runs the DSP on copies of its own,
// and the two talk through one shared buffer: orders and a DSP's state as bytes, what the DSP did as words down a ring.
// The second worker is handed the module as the machine's worker compiled it and loads none itself: Chrome hands the
// worker that loaded a module a new copy of the compiled code, some 10 MB, each time it has optimised more of it, for
// its cache, and a worker that serves, which takes no turn of its event loop, would keep every one of them.
// The module finds the hook this file leaves on the worker's global scope, `ngfxeSecondCore`: `near()` gives the
// machine's end once the second worker runs, `undefined` before, and where there can be none (no shared memory, a
// computer with few processor cores). The phone does the same with it or without.

import type { SecondPart } from "./api.ts";
import { canShare } from "./can-share.ts";
import { useMaker } from "./maker.ts";
import {
  AGAIN_MS,
  ALONE,
  Cores,
  FIRST_PART,
  pace,
  type Pace,
  type Place,
  SAID,
  type Shows,
  TRY_MOST,
  warm,
  type Why,
} from "./second-cores.ts";

/** The processor cores a computer must have for it: the machine's, the second worker's, a maker's and the page's. */
const CORES = 4;

/** The parts of one phone that may each have a second worker, the hook's `near` asked for them by number: the first, a
 *  phone's one DSP or its modem's, and the DSP of its application engine. */
const PARTS = 2;

/** The header's words. */
const ASKED = 0; // orders handed over
const GOT = 1; // orders taken
const ORDER_LEN = 2;
const TAKEN = 3; // records taken, its low word
const STEP = 4; // the step passed, its low word
const WAITS = 5; // the machine's worker waits for words
const TAIL = 6; // words put on the ring, below TURN
const HEAD = 7; // words taken off it, below TURN
const CAME = 8; // states handed over
const BODY_LEN = 9;
const ASLEEP = 10; // the second worker sleeps, and what for: 0 awake, else one of FOR_*
const BELL = 11; // what wakes it
const GONE = 12; // it runs no more
const READY = 13; // it runs: RUNS, or HOLDS with the lock it was named
const WATCHED = 15; // the page's word for that lock: WATCHES, or that it can't
const NEEDS = 14; // FOR_STEP's step, its low word
const SAVED = 16; // the bytes of a state put by, in the place of the one that comes home; 0 once taken
const HIDDEN = 17; // the page is in the background, by its own word
const TRY = 18; // odd: the second worker is to work for nothing, to show how fast it is (./second-cores.ts)
const TRIED = 19; // the last TRY it began to work for
const PACE = 20; // its rounds a ms then, once it is done
const RAN = 21; // and over the time in which it had a core, there before PACE
const ALIVE = 32; // moves with all the second worker does, off the cache line of the words above
const WORDS = 64;

/** Words of an item, and those the ring holds. */
const ITEM = 6;
const RING = ITEM << 14;
/** Where the counts of the words put and taken begin at 0 again: after whole rings, for a word's place is its number's
 *  rest by RING on both ends. At 2 ** 32, where the header's words would, no ring ends. */
const TURN = RING << 14;
/** The words on the ring, put and not yet taken. */
const onRing = (tail: number, head: number) => (tail < head ? tail - head + TURN : tail - head);
/** The place for an order: the longest there is (a start: the DSP's memories, a window of the SDRAM and one of the flash)
 *  goes over at once. One longer than its place goes over in parts. */
const ORDER_BYTES = 6 << 20;
/** ... for a family whose window of the flash goes over in orders of its own, piece by piece: its other orders are short. */
export const PIECES = 1 << 20;
/** The longest state. */
const BODY_BYTES = 1 << 20;

/** What the second worker sleeps for besides an order (`Until`): nothing, a step passed, room for an item. */
const FOR_ORDER = 1;
const FOR_STEP = 2;
const FOR_ROOM = 3;

/** Looks at the buffer before the machine's worker sleeps. */
const LOOKS = 10_000;

const RUNS = 1;
const HOLDS = 2;
const WATCHES = 1;
const CANT = 2;

/** How long the page has to say that it watches the second worker, ms: one that doesn't know of it says nothing. */
const WATCH_MS = 1000;

/** How long the machine's worker sleeps at a time, ms, and after how many such sleeps one after another without a sign of
 *  life (`ALIVE`) a second worker that no page watches is gone. The sleeps are counted, not the time: a page that stood
 *  still, or a computer, stops both workers and adds one sleep at the most. Ten seconds are far more than the longest a
 *  second worker is busy between two signs: a start, with the blocks it makes. A phone that goes on without its second
 *  worker loses nothing by a wrong guess: it has `SHORT` of them. */
const SLEEP_MS = 50;
const SLEEPS = 200;
export const SHORT = 20;

/** The buffer's bytes without its orders, which it ends in. */
const BYTES = WORDS * 4 + RING * 4 + BODY_BYTES;

class Line {
  readonly h: Int32Array;
  readonly ring: Uint32Array;
  readonly orders: Uint8Array;
  readonly bodies: Uint8Array;
  constructor(sab: SharedArrayBuffer) {
    this.h = new Int32Array(sab, 0, WORDS);
    this.ring = new Uint32Array(sab, WORDS * 4, RING);
    this.bodies = new Uint8Array(sab, (WORDS + RING) * 4, BODY_BYTES);
    this.orders = new Uint8Array(sab, BYTES);
  }

  /** Waits while word `k` is `was`: a while awake, then asleep, at most `ms`. Whether it slept that long for nothing. */
  hold(k: number, was: number, ms: number): boolean {
    for (let i = 0; i < LOOKS; i++) if (Atomics.load(this.h, k) !== was) return false;
    return Atomics.wait(this.h, k, was, ms) === "timed-out";
  }

  ringBell(): void {
    Atomics.add(this.h, BELL, 1);
    if (Atomics.load(this.h, ASLEEP) !== 0) Atomics.notify(this.h, BELL);
  }

  /** Whether the second worker can go on: an order, or what it sleeps for is there. */
  there(what: number): boolean {
    const { h } = this;
    if (Atomics.load(h, ASKED) !== Atomics.load(h, GOT)) return true;
    if (what === FOR_ORDER) return false;
    if (what === FOR_STEP) return ((Atomics.load(h, STEP) - Atomics.load(h, NEEDS)) | 0) >= 0;
    return RING - onRing(Atomics.load(h, TAIL), Atomics.load(h, HEAD)) >= ITEM;
  }

  /** Wakes the second worker where it sleeps for `what` and that is there. */
  wake(what: number): void {
    if (Atomics.load(this.h, ASLEEP) === what && this.there(what)) this.ringBell();
  }
}

/** The machine's end (`NearLine`). */
export class NearEnd {
  #l: Line;
  #bodies: number;
  #closed: () => void;
  #lost: (last: boolean) => void;
  #sleeps: number;
  #place: Place;
  /** `lost` is called once, where the second worker is given up, after `sleeps` sleeps without a sign of life, and told
   *  whether at a phone's last order: that worker may live still, and is to be ended. `place`: the processor core it
   *  asks for. */
  constructor(
    sab: SharedArrayBuffer,
    closed: () => void,
    lost: (last: boolean) => void = () => undefined,
    sleeps = SLEEPS,
    place: Place = ALONE,
  ) {
    this.#l = new Line(sab);
    this.#bodies = Atomics.load(this.#l.h, CAME);
    this.#closed = closed;
    this.#lost = lost;
    this.#sleeps = sleeps;
    this.#place = place;
  }

  /** Whether a processor core is free for the part, asked before it goes out and now and then while it is out: it has
   *  the core then until it is home. None is where the page is in the background. */
  free(): boolean {
    return this.#place.take(Atomics.load(this.#l.h, HIDDEN) !== 0);
  }

  /** Waits until word `k` is no longer `was`; at once where the second worker is gone, or is found to be. One that the
   *  page watches is never found to be so by its silence: it lives, and a debugger holds it, or its work is long. But
   *  at the `last` wait nothing it does is wanted any more, and it is given up as if it were not watched. */
  #until(k: number, was: number, last = false): void {
    const { h } = this.#l;
    let alive = Atomics.load(h, ALIVE);
    for (let slept = 0; Atomics.load(h, k) === was && Atomics.load(h, GONE) === 0;) {
      if (!this.#l.hold(k, was, SLEEP_MS)) continue;
      const now = Atomics.load(h, ALIVE);
      slept = now === alive && (last || Atomics.load(h, WATCHED) !== WATCHES) ? slept + 1 : 0;
      alive = now;
      if (slept < this.#sleeps) continue;
      Atomics.store(h, GONE, 1);
      this.#lost(last);
    }
  }

  /** The phone that had it is gone: another may have it. */
  close(): void {
    this.#place.leave();
    this.#closed();
  }

  /** This worker's time, ms. */
  clock(): number {
    return performance.now();
  }

  order(b: Uint8Array): void {
    this.#hands(b, false);
  }

  /** The last order of a phone's: the closing waits for no second worker that stands still. Whether it is there for
   *  another phone. */
  last(b: Uint8Array): boolean {
    return this.#hands(b, true);
  }

  /** Hands an order over, a part at a time where it is longer than its place; each once the one before is taken. */
  #hands(b: Uint8Array, last: boolean): boolean {
    const { h, orders } = this.#l;
    for (let at = 0; at < b.length; at += orders.length) {
      const got = Atomics.load(h, GOT);
      if (got !== Atomics.load(h, ASKED)) this.#until(GOT, got, last);
      if (Atomics.load(h, GONE) !== 0) return false;
      orders.set(b.subarray(at, at + orders.length));
      h[ORDER_LEN] = b.length;
      Atomics.add(h, ASKED, 1);
      // it sleeps on the orders until its node is made, on the bell after that
      Atomics.notify(h, ASKED);
      this.#l.ringBell();
    }
    return true;
  }

  passed(taken: number, step: number): void {
    const { h } = this.#l;
    Atomics.store(h, TAKEN, taken | 0);
    Atomics.store(h, STEP, step | 0);
    this.#l.wake(FOR_STEP);
  }

  take(out: Uint32Array, wait: boolean): number {
    const { h, ring } = this.#l;
    const head = Atomics.load(h, HEAD);
    let n = onRing(Atomics.load(h, TAIL), head);
    if (n === 0 && wait) {
      Atomics.store(h, WAITS, 1);
      this.#until(TAIL, head);
      n = onRing(Atomics.load(h, TAIL), head);
      Atomics.store(h, WAITS, 0);
    }
    n = Math.min(n, out.length);
    if (n === 0) return 0;
    const at = head % RING;
    const one = Math.min(n, RING - at);
    out.set(ring.subarray(at, at + one));
    if (one < n) out.set(ring.subarray(0, n - one), one);
    Atomics.store(h, HEAD, (head + n) % TURN);
    this.#l.wake(FOR_ROOM);
    return n;
  }

  /** The state that comes home; nothing from a second worker that is gone, never the one before. */
  body(): Uint8Array {
    const { h, bodies } = this.#l;
    this.#until(CAME, this.#bodies);
    this.#place.leave();
    if (Atomics.load(h, CAME) === this.#bodies) return new Uint8Array(0);
    this.#bodies = Atomics.load(h, CAME);
    return bodies.slice(0, h[BODY_LEN]);
  }

  /** The state put by since the last time, if any. */
  saved(): Uint8Array | undefined {
    const { h, bodies } = this.#l;
    const n = Atomics.load(h, SAVED);
    if (n === 0) return undefined;
    const b = bodies.slice(0, n);
    Atomics.store(h, SAVED, 0);
    return b;
  }
}

/** The second worker's end (`FarLine`). It leaves nothing for the engine to clear away: a worker that serves has no turn
 *  of its event loop, and WebKit kept every order there, a gigabyte in a minute's call. So what the module looks at and
 *  puts is read and written in its memory by address, not through a view made for each. */
export class FarEnd {
  #l: Line;
  #memory: WebAssembly.Memory;
  /** The words of the module's memory, and its bytes: other views only where that grew. */
  #words: Uint32Array;
  #bytes: Uint8Array;
  /** The order taken last. All of them use this one buffer, as long as the longest so far: the module's glue copies an
   *  order into the module's memory before the module goes on, and only `order` writes here, which the module calls when
   *  it is done with the one before. */
  #order = new Uint8Array(0);
  /** What it says once it runs: RUNS or HOLDS. */
  #runs: number;
  constructor(sab: SharedArrayBuffer, memory: WebAssembly.Memory, runs: number) {
    this.#l = new Line(sab);
    this.#runs = runs;
    this.#memory = memory;
    this.#words = new Uint32Array(memory.buffer);
    this.#bytes = new Uint8Array(memory.buffer);
    warm();
  }

  /** A sign of life. */
  #lives(): void {
    Atomics.add(this.#l.h, ALIVE, 1);
  }

  /** With nothing to do for the phone: shows how fast it is, where it is asked to. */
  #tries(): void {
    const { h } = this.#l;
    const n = Atomics.load(h, TRY);
    if (n % 2 === 0 || n === Atomics.load(h, TRIED)) return;
    const till = performance.now() + 2 * TRY_MOST;
    Atomics.store(h, PACE, 0);
    Atomics.store(h, TRIED, n);
    const { all, ran } = pace(() => Atomics.load(h, TRY) !== n || performance.now() > till);
    Atomics.store(h, RAN, ran);
    Atomics.store(h, PACE, Math.max(1, all));
  }

  #own(): Uint32Array {
    if (this.#words.buffer !== this.#memory.buffer) {
      this.#words = new Uint32Array(this.#memory.buffer);
      this.#bytes = new Uint8Array(this.#memory.buffer);
    }
    return this.#words;
  }

  /** This worker's time, ms. */
  clock(): number {
    return performance.now();
  }

  /** Four words to `to`, an address in the module's memory. */
  look(to: number): void {
    const { h } = this.#l;
    this.#lives();
    const own = this.#own();
    const at = to >>> 2;
    own[at] = Atomics.load(h, TAKEN);
    own[at + 1] = Atomics.load(h, STEP);
    own[at + 2] = Atomics.load(h, WAITS);
    // last: what is passed after an order may lie past the point it goes back to
    own[at + 3] = Atomics.load(h, ASKED) === Atomics.load(h, GOT) ? 0 : 1;
  }

  order(): Uint8Array {
    const { h, orders } = this.#l;
    // from the first time on, not before: only here does it hear a try, and its module's start takes longer than one waits
    if (Atomics.load(h, READY) === 0) Atomics.store(h, READY, this.#runs);
    for (let at = 0; ; at += orders.length) {
      for (let got = Atomics.load(h, GOT); got === Atomics.load(h, ASKED);) {
        this.#lives();
        this.#tries();
        this.#l.hold(ASKED, got, 1000);
      }
      const len = h[ORDER_LEN] ?? 0;
      if (this.#order.length < len) this.#order = new Uint8Array(len);
      this.#order.set(orders.subarray(0, len - at), at);
      Atomics.add(h, GOT, 1);
      Atomics.notify(h, GOT);
      if (at + orders.length >= len) return this.#order.subarray(0, len);
    }
  }

  /** Puts the `len` words from `from` on, an address in the module's memory; how many there was room for. */
  put(from: number, len: number): number {
    const { h, ring } = this.#l;
    const tail = Atomics.load(h, TAIL);
    const room = RING - onRing(tail, Atomics.load(h, HEAD));
    const n = Math.min(len, room - (room % ITEM));
    if (n === 0) return 0;
    const own = this.#own();
    const at = tail % RING;
    const first = from >>> 2;
    for (let i = 0; i < n; i++) ring[at + i < RING ? at + i : at + i - RING] = own[first + i] ?? 0;
    Atomics.store(h, TAIL, (tail + n) % TURN);
    if (Atomics.load(h, WAITS) !== 0) Atomics.notify(h, TAIL);
    return n;
  }

  body(b: Uint8Array): void {
    const { h, bodies } = this.#l;
    // it lies over what was put by last, which nobody wants any more
    Atomics.store(h, SAVED, 0);
    bodies.set(b);
    h[BODY_LEN] = b.length;
    Atomics.add(h, CAME, 1);
    Atomics.notify(h, CAME);
  }

  /** Whether the state put by before is taken. */
  saves(): boolean {
    return Atomics.load(this.#l.h, SAVED) === 0;
  }

  /** Puts a state by, the `len` bytes from `from` on, an address in the module's memory: there once it is whole. One
   *  that is longer than its place is left out. */
  save(from: number, len: number): void {
    const { h, bodies } = this.#l;
    if (len > bodies.length) return;
    this.#own();
    const own = this.#bytes;
    for (let i = 0; i < len; i++) bodies[i] = own[from + i] ?? 0;
    Atomics.store(h, SAVED, len);
  }

  /** Sleeps, a second at most, until an order comes or `what` (FOR_*, `step` with FOR_STEP) is there. It is ahead of the
   *  machine by most of its lead then, or has nothing to do: to look for a while first would only keep a core busy. */
  rest(what: number, step: number): void {
    const { h } = this.#l;
    Atomics.store(h, NEEDS, step | 0);
    const bell = Atomics.load(h, BELL);
    if (what === FOR_ORDER) this.#tries();
    Atomics.store(h, ASLEEP, what);
    if (!this.#l.there(what)) Atomics.wait(h, BELL, bell, 1000);
    Atomics.store(h, ASLEEP, 0);
  }
}

/** What the module asks (module head), handing over itself, compiled: for the part of the phone by number (`PARTS`). */
export interface SecondCore {
  near(module: WebAssembly.Module, part?: number): NearEnd | undefined;
}

/** What the second worker is started with: the line's buffer, the module it runs, and the lock it holds as it lives. */
export interface SecondStart {
  sab: SharedArrayBuffer;
  module: WebAssembly.Module;
  lock: string;
}

/** What the machine's worker tells its page of a second worker that holds its lock (`watchSecond`). */
export interface SecondHeld {
  second: { sab: SharedArrayBuffer; lock: string };
}

/** The second worker is gone: said, and all that waits for it woken. */
function over(h: Int32Array): void {
  Atomics.store(h, GONE, 1);
  for (const k of [GONE, GOT, TAIL, CAME]) Atomics.notify(h, k);
}

/** On the page: watches the second worker of the core in `worker`, called before anything else hears that one. A worker
 *  that the browser ends says nothing, and what the browser says of it goes to the worker that started it, which waits
 *  for it and hears nothing. But a browser lets a worker's locks go when it ends, however that comes, and at no other
 *  time: not while a debugger holds it, nor while the page or the computer sleeps. */
export function watchSecond(worker: Worker): void {
  worker.addEventListener("message", (ev: MessageEvent<Partial<SecondHeld> | null>) => {
    const held = ev.data?.second;
    if (held === undefined) return;
    // no message of the core's: its client knows none like it
    ev.stopImmediatePropagation();
    void watch(new Int32Array(held.sab, 0, WORDS), held.lock);
  });
}

async function watch(h: Int32Array, lock: string): Promise<void> {
  const seen = (): void => {
    Atomics.store(h, HIDDEN, document.visibilityState === "hidden" ? 1 : 0);
  };
  if (typeof document === "object") {
    seen();
    document.addEventListener("visibilitychange", seen);
  }
  try {
    const gone = await navigator.locks.request(lock, { ifAvailable: true }, (l) => l !== null);
    if (!gone) {
      Atomics.store(h, WATCHED, WATCHES);
      await navigator.locks.request(lock, () => undefined);
    }
    over(h);
    if (typeof document === "object") document.removeEventListener("visibilitychange", seen);
  } catch {
    Atomics.store(h, WATCHED, CANT);
  }
}

/** Takes `lock` for as long as this worker lives; whether it has it. */
function hold(lock: string): Promise<boolean> {
  return new Promise((done) => {
    if (!("locks" in navigator)) {
      done(false);
      return;
    }
    navigator.locks
      .request(lock, () => {
        done(true);
        return new Promise<never>(() => undefined);
      })
      .catch(() => done(false));
  });
}

/** A second worker with its line. */
class Second implements Shows {
  readonly sab: SharedArrayBuffer;
  readonly h: Int32Array;
  readonly lock = `ngfxe-second-${crypto.randomUUID()}`;
  given = false;
  #worker: Worker | null = null;
  #told: number | null = null;
  constructor(spawn: () => Worker, module: WebAssembly.Module, orders: number) {
    this.sab = new SharedArrayBuffer(BYTES + orders);
    const h = new Int32Array(this.sab, 0, WORDS);
    this.h = h;
    try {
      const w = spawn();
      this.#worker = w;
      w.onerror = () => over(h);
      w.postMessage({ sab: this.sab, module, lock: this.lock } satisfies SecondStart);
    } catch {
      Atomics.store(h, GONE, 1);
    }
  }

  /** Whether it has taken all it was handed: one that has not would have the next phone wait for it. */
  idle(): boolean {
    return Atomics.load(this.h, ASKED) === Atomics.load(this.h, GOT);
  }

  /** Whether it runs, and the page watches it, or can't: one that is gone before that is never lent. */
  runs(tell: (said: SecondHeld) => void): boolean {
    const { h, sab, lock } = this;
    if (Atomics.load(h, READY) === 0) return false;
    if (Atomics.load(h, READY) === HOLDS && Atomics.load(h, WATCHED) === 0) {
      if (this.#told === null) {
        this.#told = performance.now();
        tell({ second: { sab, lock } });
      }
      if (performance.now() - this.#told <= WATCH_MS) return false;
    }
    return Atomics.load(h, GONE) === 0;
  }

  end(): void {
    this.#worker?.terminate();
  }

  begins(): number {
    return Atomics.add(this.h, TRY, 1) + 1;
  }
  works(n: number): boolean {
    const { h } = this;
    if (Atomics.load(h, TRIED) === n) return true;
    // it sleeps on the orders until its node is made, on the bell after that
    Atomics.notify(h, ASKED);
    Atomics.add(h, BELL, 1);
    Atomics.notify(h, BELL);
    return false;
  }
  ends(): void {
    Atomics.add(this.h, TRY, 1);
  }
  pace(n: number): Pace | undefined {
    const all = Atomics.load(this.h, TRIED) === n ? Atomics.load(this.h, PACE) : 0;
    return all === 0 ? undefined : { all, ran: Atomics.load(this.h, RAN) };
  }
}

/** The parts of a phone with several that may have a second worker, as the page asked for them: its modem's DSP. With
 *  its application engine's there too a page holds some hundred megabytes more: that one has a worker only where the
 *  page names it or wants three threads. */
export const partsOf = (second: boolean | SecondPart, threads?: 2 | 3): number[] => {
  if (second === "engine") return [1];
  if (second === true && threads === 3) return [0, 1];
  return second === false ? [] : [0];
};

/** How a family's phones have their second workers. */
export interface SecondWays {
  /** The place for an order, bytes. */
  orders?: number;
  /** As `NearEnd` has it. */
  sleeps?: number;
  /** The parts that may have one, by number (`PARTS`), each only on a core that is found free; left out: the first, on
   *  any computer of `CORES`. */
  parts?: readonly number[];
  /** The threads the page wants, the machine's among them, whatever cores are free; left out: as many as are. */
  threads?: 2 | 3;
}

/** How many parts of the phone may run beside the machine now, and why no more. */
export interface Threads {
  beside: number;
  why: Why;
}

/** Leaves on this scope what tells it, `ngfxeThreads`, with second workers or without. */
function tellThreads(now: () => Threads): void {
  (globalThis as unknown as { ngfxeThreads?: () => Threads }).ngfxeThreads = now;
}

/** Leaves the hook on this scope: a second worker is started by `spawn` when a phone first asks for it. */
export function secondCore(
  spawn: () => Worker,
  { orders = ORDER_BYTES, sleeps = SLEEPS, parts, threads }: SecondWays = {},
): SecondCore | null {
  const none = (why: Why): null => {
    tellThreads(() => ({ beside: 0, why }));
    return null;
  };
  if (typeof Worker !== "function" || !canShare()) return none("memory");
  const said = threads !== undefined;
  const wanted = parts === undefined ? [0] : threads === 2 && parts.length > 1 ? [FIRST_PART] : parts;
  // one for the machine and one for the page, whatever else runs
  const most = Math.min(PARTS, navigator.hardwareConcurrency - 2);
  if (!said && (parts === undefined ? navigator.hardwareConcurrency < CORES : most < 1)) return none("few");
  const cores = said || parts === undefined ? null : new Cores(most);
  // the scope's own, which the core's layers have not taken over yet
  const tell = postMessage.bind(globalThis) as (said: SecondHeld) => void;
  const seconds = new Map<number, Second>();
  let refused = -Infinity;
  tellThreads(() => {
    const all = [...seconds.values()];
    const gone = all.filter((s) => Atomics.load(s.h, GONE) !== 0).length;
    const lent = all.filter((s) => s.given && Atomics.load(s.h, GONE) === 0).length;
    const beside = cores === null ? lent : Math.min(lent, cores.free);
    if (beside >= wanted.length) return { beside, why: "" };
    return { beside, why: gone > 0 ? "lost" : (cores?.why ?? "") || "waits" };
  });
  const hook: SecondCore = {
    near(module, part = 0) {
      if (!wanted.includes(part) || performance.now() - refused < AGAIN_MS) return undefined;
      let s = seconds.get(part);
      if (s === undefined) {
        s = new Second(spawn, module, orders);
        seconds.set(part, s);
      }
      const one = s;
      if (one.given || !one.runs(tell) || !one.idle()) return undefined;
      const place = cores !== null ? cores.lend(one) : parts === undefined ? ALONE : SAID;
      if (place === undefined) {
        refused = performance.now();
        return undefined;
      }
      one.given = true;
      return new NearEnd(
        one.sab,
        () => {
          one.given = false;
          cores?.back(one);
        },
        (last) => {
          one.end();
          // it was only busy, most likely: the next phone has another. One given up as its phone ran is lost for good
          if (last) seconds.delete(part);
        },
        sleeps,
        place,
      );
    },
  };
  (globalThis as unknown as { ngfxeSecondCore?: SecondCore }).ngfxeSecondCore = hook;
  return hook;
}

/** A module that runs a processor of a phone ahead: a family's machine module's glue. */
export interface SecondGlue {
  default: (given: { module_or_path: WebAssembly.Module }) => Promise<{ readonly memory: WebAssembly.Memory }>;
  second_serve: (far: FarEnd) => boolean;
}

/** The shortest module there is. */
const EMPTY_MODULE = [0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0];

/** Has this worker's blocks made on a maker of its own (./maker.ts), which runs once this is done: a worker that serves
 *  can start none, and reads what its maker says in the ring alone. The maker is handed this worker's `module`, or null
 *  where the browser cannot send one: it loads its own then. Without a maker this worker makes its blocks itself. */
export function ownMaker(spawn: () => Worker, module: WebAssembly.Module): Promise<void> {
  return new Promise((done) => {
    try {
      const w = spawn();
      w.addEventListener("message", () => done(), { once: true });
      w.addEventListener("error", () => done(), { once: true });
      try {
        w.postMessage({ module });
      } catch {
        w.postMessage({ module: null });
      }
      // answered as soon as it runs, by a message, for it has no ring yet
      w.postMessage({ warm: 0, bytes: Uint8Array.from(EMPTY_MODULE) });
      useMaker([w], { ringOnly: true });
    } catch {
      done();
    }
  });
}

/** Runs this worker as the second one over `glue`, its maker started by `maker`: it serves until its line ends, and
 *  answers no message meanwhile. */
export function runSecondWorker(glue: SecondGlue, maker: () => Worker): void {
  self.onmessage = async (ev: MessageEvent<SecondStart>) => {
    const { sab, module, lock } = ev.data;
    const h = new Int32Array(sab, 0, WORDS);
    try {
      const [{ memory }, holds] = await Promise.all([
        glue.default({ module_or_path: module }),
        hold(lock),
        ownMaker(maker, module),
      ]);
      const far = new FarEnd(sab, memory, holds ? HOLDS : RUNS);
      while (glue.second_serve(far));
    } finally {
      over(h);
    }
  };
}
