// SPDX-License-Identifier: MPL-2.0
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AGAIN_MS, Cores, pace, type Pace, type Place, type Shows } from "../src/second-cores.ts";

/** A computer of `cores` processor cores of which other programs take `others`: all at work share the rest, each as slow
 *  as they are too many. Its time goes on by itself, by a look at the clock: there are two in each work of a try. */
class Computer implements Disposable {
  others = 0;
  now = 0;
  looks = 0;
  readonly at = new Set<object>([this]);
  readonly cores: number;
  constructor(cores: number) {
    this.cores = cores;
    vi.spyOn(performance, "now").mockImplementation(() => (this.now += 0.025 * this.slow()));
    // the machine's worker sleeps
    vi.spyOn(Atomics, "wait").mockImplementation((_a, _i, _v, ms) => {
      this.now += ms ?? 0;
      return "timed-out";
    });
  }
  slow(): number {
    return Math.max(1, (this.at.size + this.others) / this.cores);
  }
  [Symbol.dispose](): void {
    vi.restoreAllMocks();
  }
}

/** A second worker on it; `dead`, one that does nothing any more; `core`, how fast its core is beside the others; `idles`,
 *  how many ms of a try after its first the core is at a third of that speed. */
class Second implements Shows {
  dead = false;
  core = 1;
  idles = 0;
  #tries = 0;
  #from = 0;
  #pace = { all: 0, ran: 0 };
  #on: Computer;
  constructor(on: Computer) {
    this.#on = on;
  }
  begins(): number {
    this.#on.looks += 1;
    this.#tries += 1;
    this.#from = this.#on.now;
    if (!this.dead) this.#on.at.add(this);
    return 1;
  }
  works(): boolean {
    return !this.dead;
  }
  ends(): void {
    const lost = this.#tries > 1 ? (this.idles * 2) / 3 / (this.#on.now - this.#from) : 0;
    const ran = ((1 - lost) * this.core * 4000) / 0.05;
    this.#pace = { all: ran / this.#on.slow(), ran };
    this.#on.at.delete(this);
  }
  pace(): Pace | undefined {
    return this.dead ? undefined : this.#pace;
  }
}

let on: Computer;
const computer = (cores: number): Computer => (on = new Computer(cores));
beforeEach(() => {
  computer(8);
});
afterEach(() => {
  on[Symbol.dispose]();
});

/** The places of `n` second workers lent one after the other. */
const lent = (cores: Cores, n: number): (Place | undefined)[] =>
  Array.from({ length: n }, () => cores.lend(new Second(on)));
const take = (places: (Place | undefined)[]): (boolean | undefined)[] => places.map((p) => p?.take(false));

describe("the processor cores for a phone's parts", () => {
  it("are as many as are free, up to the most there may be", () => {
    expect(take(lent(new Cores(2), 2))).toEqual([true, true]);
    expect(take(lent(new Cores(1), 2))).toEqual([true, false]);
  });

  it.each([
    [3, 0, [true, true]],
    [2, 0, [true, false]],
    [1, 0, [undefined, undefined]],
    [8, 5, [true, true]],
    [4, 3, [true, false]],
    [2, 1, [undefined, undefined]],
  ])("of %i cores with %i busy: %j", (cores, others, got) => {
    computer(cores).others = others;
    expect(take(lent(new Cores(2), 2))).toEqual(got);
  });

  it("go to the part that asks first, and on to the other once it is home", () => {
    computer(2);
    const [a, b] = lent(new Cores(2), 2);
    expect(b?.take(false)).toBe(true);
    expect([a?.take(false), b?.take(false)]).toEqual([false, true]);
    b?.leave();
    expect([a?.take(false), b?.take(false)]).toEqual([true, false]);
  });

  it("are none while the page is in the background", () => {
    const [a] = lent(new Cores(2), 1);
    expect(a?.take(true)).toBe(false);
    expect(a?.take(false)).toBe(true);
    // out already: it is to come home
    expect(a?.take(true)).toBe(false);
  });

  it("are looked for again after a minute where there were too few, and never otherwise", () => {
    computer(3).others = 2;
    const places = lent(new Cores(2), 2);
    expect(take(places)).toEqual([true, false]);
    const { looks } = on;
    on.others = 0;
    expect(take(places)).toEqual([true, false]);
    expect(on.looks).toBe(looks);
    on.now += AGAIN_MS;
    // the first is out and works for the phone meanwhile, as this computer has it
    on.at.add(places);
    expect(take(places)).toEqual([true, true]);
    const now = on.looks;
    on.now += AGAIN_MS;
    expect(take(places)).toEqual([true, true]);
    expect(on.looks).toBe(now);
  });

  it("are none where only slow ones are free, as fast as those are alone and together", () => {
    const [slow, fast] = [new Second(on), new Second(on)];
    slow.core = 0.35;
    const cores = new Cores(2);
    expect(cores.lend(slow)).toBeUndefined();
    expect(cores.lend(fast)?.take(false)).toBe(true);
  });

  it("are free though a core that was idle takes a while to come to its speed", () => {
    const s = new Second(on);
    s.idles = 2;
    expect(new Cores(1).lend(s)?.take(false)).toBe(true);
  });

  it.each([
    [8, 0, 1, 2, ""],
    [4, 3, 1, 1, "cores"],
    [4, 4, 1, 0, "cores"],
    [2, 1, 1, 0, "cores"],
    [8, 0, 0.35, 0, "slower"],
  ])(
    "of %i cores with %i busy, the second workers' as fast as %d: %i free, for the rest %j",
    (n, others, core, free, why) => {
      computer(n).others = others;
      const cores = new Cores(2);
      expect([cores.free, cores.why]).toEqual([0, "waits"]);
      for (const s of [new Second(on), new Second(on)]) {
        s.core = core;
        cores.lend(s);
      }
      expect([cores.free, cores.why]).toEqual([free, why]);
    },
  );

  it("are told by a pace that leaves out the time in which something else had the core", () => {
    let [looks, works] = [0, 400];
    // 3 ms gone in one of fifty works
    vi.spyOn(performance, "now").mockImplementation(() => (on.now += ++looks % 50 === 0 ? 3 : 0.05));
    const { all, ran } = pace(() => --works === 0);
    expect([Math.round(all / 4000), Math.round(ran / 4000)]).toEqual([9, 20]);
    vi.spyOn(performance, "now").mockImplementation(() => (on.now += 3));
    works = 5;
    expect(pace(() => --works === 0).ran).toBe(2 ** 31 - 1);
  });

  it("are none for a second worker that does not answer", () => {
    const dead = new Second(on);
    dead.dead = true;
    const cores = new Cores(2);
    expect(cores.lend(dead)).toBeUndefined();
    expect(cores.lend(new Second(on))?.take(false)).toBe(true);
  });
});
