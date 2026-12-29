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

import { canShare } from "./can-share.ts";
import { useMaker } from "./maker.ts";

/** The processor cores a computer must have for it: the machine's, the second worker's, a maker's and the page's. */
const CORES = 4;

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
const READY = 13;
const NEEDS = 14; // FOR_STEP's step, its low word
const WORDS = 64;

/** Words of an item, and those the ring holds. */
const ITEM = 6;
const RING = ITEM << 14;
/** Where the counts of the words put and taken begin at 0 again: after whole rings, for a word's place is its number's
 *  rest by RING on both ends. At 2 ** 32, where the header's words would, no ring ends. */
const TURN = RING << 14;
/** The words on the ring, put and not yet taken. */
const onRing = (tail: number, head: number) => (tail < head ? tail - head + TURN : tail - head);
/** The longest order (a start: the DSP's memories, a window of the SDRAM and one of the flash) and the longest state. */
const ORDER_BYTES = 6 << 20;
const BODY_BYTES = 1 << 20;

/** What the second worker sleeps for besides an order (`Until`): nothing, a step passed, room for an item. */
const FOR_ORDER = 1;
const FOR_STEP = 2;
const FOR_ROOM = 3;

/** Looks at the buffer before the machine's worker sleeps. */
const LOOKS = 10_000;

const BYTES = WORDS * 4 + RING * 4 + ORDER_BYTES + BODY_BYTES;

class Line {
  readonly h: Int32Array;
  readonly ring: Uint32Array;
  readonly orders: Uint8Array;
  readonly bodies: Uint8Array;
  constructor(sab: SharedArrayBuffer) {
    this.h = new Int32Array(sab, 0, WORDS);
    this.ring = new Uint32Array(sab, WORDS * 4, RING);
    this.orders = new Uint8Array(sab, (WORDS + RING) * 4, ORDER_BYTES);
    this.bodies = new Uint8Array(sab, (WORDS + RING) * 4 + ORDER_BYTES, BODY_BYTES);
  }

  /** Waits while word `k` is `was`: a while awake, then asleep, at most `ms`. */
  hold(k: number, was: number, ms: number): void {
    for (let i = 0; i < LOOKS; i++) if (Atomics.load(this.h, k) !== was) return;
    Atomics.wait(this.h, k, was, ms);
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
  constructor(sab: SharedArrayBuffer, closed: () => void) {
    this.#l = new Line(sab);
    this.#bodies = Atomics.load(this.#l.h, CAME);
    this.#closed = closed;
  }

  /** The phone that had it is gone: another may have it. */
  close(): void {
    this.#closed();
  }

  /** This worker's time, ms. */
  clock(): number {
    return performance.now();
  }

  order(b: Uint8Array): void {
    const { h, orders } = this.#l;
    for (let got = Atomics.load(h, GOT); got !== Atomics.load(h, ASKED); got = Atomics.load(h, GOT)) {
      if (Atomics.load(h, GONE) !== 0) return;
      this.#l.hold(GOT, got, 50);
    }
    orders.set(b);
    h[ORDER_LEN] = b.length;
    Atomics.add(h, ASKED, 1);
    // it sleeps on the orders until its node is made, on the bell after that
    Atomics.notify(h, ASKED);
    this.#l.ringBell();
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
      while (n === 0 && Atomics.load(h, GONE) === 0) {
        this.#l.hold(TAIL, head, 50);
        n = onRing(Atomics.load(h, TAIL), head);
      }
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
    while (Atomics.load(h, CAME) === this.#bodies && Atomics.load(h, GONE) === 0) this.#l.hold(CAME, this.#bodies, 50);
    if (Atomics.load(h, CAME) === this.#bodies) return new Uint8Array(0);
    this.#bodies = Atomics.load(h, CAME);
    return bodies.slice(0, h[BODY_LEN]);
  }
}

/** The second worker's end (`FarLine`). It leaves nothing for the engine to clear away: a worker that serves has no turn
 *  of its event loop, and WebKit kept every order there, a gigabyte in a minute's call. So what the module looks at and
 *  puts is read and written in its memory by address, not through a view made for each. */
export class FarEnd {
  #l: Line;
  #memory: WebAssembly.Memory;
  /** The words of the module's memory: another view only where that grew. */
  #words: Uint32Array;
  /** The order taken last. All of them use this one buffer: the module's glue copies an order into the module's memory
   *  before the module goes on, and only `order` writes here, which the module calls when it is done with the one before. */
  #order = new Uint8Array(ORDER_BYTES);
  constructor(sab: SharedArrayBuffer, memory: WebAssembly.Memory) {
    this.#l = new Line(sab);
    this.#memory = memory;
    this.#words = new Uint32Array(memory.buffer);
  }

  #own(): Uint32Array {
    if (this.#words.buffer !== this.#memory.buffer) this.#words = new Uint32Array(this.#memory.buffer);
    return this.#words;
  }

  /** This worker's time, ms. */
  clock(): number {
    return performance.now();
  }

  /** Four words to `to`, an address in the module's memory. */
  look(to: number): void {
    const { h } = this.#l;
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
    for (let got = Atomics.load(h, GOT); got === Atomics.load(h, ASKED);) this.#l.hold(ASKED, got, 1000);
    const b = this.#order.subarray(0, h[ORDER_LEN]);
    b.set(orders.subarray(0, b.length));
    Atomics.add(h, GOT, 1);
    Atomics.notify(h, GOT);
    return b;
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
    bodies.set(b);
    h[BODY_LEN] = b.length;
    Atomics.add(h, CAME, 1);
    Atomics.notify(h, CAME);
  }

  /** Sleeps, a second at most, until an order comes or `what` (FOR_*, `step` with FOR_STEP) is there. It is ahead of the
   *  machine by most of its lead then, or has nothing to do: to look for a while first would only keep a core busy. */
  rest(what: number, step: number): void {
    const { h } = this.#l;
    Atomics.store(h, NEEDS, step | 0);
    const bell = Atomics.load(h, BELL);
    Atomics.store(h, ASLEEP, what);
    if (!this.#l.there(what)) Atomics.wait(h, BELL, bell, 1000);
    Atomics.store(h, ASLEEP, 0);
  }
}

/** What the module asks (module head), handing over itself, compiled. */
export interface SecondCore {
  near(module: WebAssembly.Module): NearEnd | undefined;
}

/** What the second worker is started with: the line's buffer and the module it runs. */
export interface SecondStart {
  sab: SharedArrayBuffer;
  module: WebAssembly.Module;
}

/** Leaves the hook on this scope: the second worker is started by `spawn` when a phone first asks for it. */
export function secondCore(spawn: () => Worker): SecondCore | null {
  if (typeof Worker !== "function" || !canShare() || navigator.hardwareConcurrency < CORES) return null;
  let sab: SharedArrayBuffer | null = null;
  let given = false;
  const hook: SecondCore = {
    near(module) {
      if (sab === null) {
        sab = new SharedArrayBuffer(BYTES);
        const h = new Int32Array(sab, 0, WORDS);
        try {
          const w = spawn();
          w.onerror = () => {
            Atomics.store(h, GONE, 1);
          };
          w.postMessage({ sab, module } satisfies SecondStart);
        } catch {
          Atomics.store(h, GONE, 1);
        }
      }
      const h = new Int32Array(sab, 0, WORDS);
      if (given || Atomics.load(h, READY) === 0 || Atomics.load(h, GONE) !== 0) return undefined;
      given = true;
      return new NearEnd(sab, () => {
        given = false;
      });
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
 *  can start none, and reads what its maker says in the ring alone. Without one it makes its blocks itself. */
export function ownMaker(spawn: () => Worker): Promise<void> {
  return new Promise((done) => {
    try {
      const w = spawn();
      w.addEventListener("message", () => done(), { once: true });
      w.addEventListener("error", () => done(), { once: true });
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
    const { sab, module } = ev.data;
    const h = new Int32Array(sab, 0, WORDS);
    try {
      const [{ memory }] = await Promise.all([glue.default({ module_or_path: module }), ownMaker(maker)]);
      Atomics.store(h, READY, 1);
      const far = new FarEnd(sab, memory);
      while (glue.second_serve(far));
    } finally {
      for (const k of [GONE, GOT, TAIL, CAME]) {
        if (k === GONE) Atomics.store(h, k, 1);
        Atomics.notify(h, k);
      }
    }
  };
}
