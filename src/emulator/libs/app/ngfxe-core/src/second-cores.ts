// SPDX-License-Identifier: MPL-2.0
// Which parts of a phone run beside the machine (./second.ts), where a phone has several of them: as many as there are
// processor cores free. That is measured, never guessed from the computer's count of cores: other programs take them,
// two threads on one core count as two, slow cores as much as fast ones, and Safari says four or eight whatever there is.
// All at work at once must each be nearly as fast as each is alone, and none much slower than the machine's worker.

/** What a look is made of: work of so many rounds, which on a core shared with others takes longer. */
const ROUNDS = 4000;
let x = 1;
function works(): void {
  for (let i = 0; i < ROUNDS; i++) x = (Math.imul(x, 1103515245) + 12345) | 0;
}

/** Works until the engine has made its fastest code of it, some 3 ms, once a worker: before that a look would find the
 *  worker slow, not its core. */
export function warm(): void {
  for (let i = 0; i < 750; i++) works();
}

/** How fast a worker was in a try, rounds a ms: over all of it, and over the time in which it had a core. */
export interface Pace {
  all: number;
  ran: number;
}

/** One work of a look that took longer than this, ms, some twenty times what it needs: something else had the core. */
const STOOD_MS = 2;
/** The pace of a worker that had no core at all in its try: more than any has beside others. */
const MOST = 2 ** 31 - 1;

/** Works until `ends`: how fast. */
export function pace(ends: () => boolean): Pace {
  const from = performance.now();
  let [n, ran, last] = [0, 0, from];
  do {
    works();
    n += ROUNDS;
    const now = performance.now();
    if (now - last <= STOOD_MS) ran += now - last;
    last = now;
  } while (!ends());
  return { all: n / (last - from), ran: Math.min(n / ran, MOST) };
}

/** A second worker that can show how fast it is, while it has nothing to do for its phone. */
export interface Shows {
  /** It is to work, from now on: the number of the try. */
  begins(): number;
  /** Whether it works for try `n`; it is woken where it doesn't yet. */
  works(n: number): boolean;
  ends(): void;
  /** How fast it was in try `n`, once it is done with it. */
  pace(n: number): Pace | undefined;
}

/** How long a try is, ms, and the most the machine's worker waits for a second one to begin or to end it. A core that
 *  was idle takes some ms to come to its full speed: on a laptop with a phone at rest tries of 3 ms found none free in
 *  one of six. */
const TRY_MS = 10;
export const TRY_MOST = 20;
/** The least of its pace alone that each must keep beside the others for its core to be free. A computer runs slower
 *  with more of its cores at work, by a tenth or two; two threads on one core get some half each. Alone, the time in
 *  which it stood still doesn't count: where other programs have all cores, each has half a core alone already. */
export const KEEPS = 0.72;
/** The least of the machine's worker's pace that a second one must have: on a slow core of a phone or a laptop it has a
 *  third or so, and the machine would wait for it. */
export const LEAST = 0.6;
/** How long after a look that found fewer free cores than there may be the next one comes, ms. */
export const AGAIN_MS = 60_000;

/** How fast `those` are at work together, before them the worker that calls, where it works `along`; 0 for one that did
 *  not come to it. */
function paces(those: readonly Shows[], along: boolean): Pace[] {
  const tries = those.map((s) => ({ s, n: s.begins() }));
  const all = (there: (of: { s: Shows; n: number }) => boolean): void => {
    const till = performance.now() + TRY_MOST;
    while (!tries.every(there) && performance.now() < till);
  };
  all(({ s, n }) => s.works(n));
  const till = performance.now() + TRY_MS;
  const mine = along ? [pace(() => performance.now() >= till)] : [];
  if (!along) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, TRY_MS);
  for (const { s } of tries) s.ends();
  all(({ s, n }) => s.pace(n) !== undefined);
  return [...mine, ...tries.map(({ s, n }) => s.pace(n) ?? { all: 0, ran: 0 })];
}

/** The part that goes out where a page asks for one of several and names none, by number (./second.ts): the modem's,
 *  which has work in all a phone does; the application engine's DSP has some only where the phone plays or films. */
export const FIRST_PART = 0;

/** Why no more parts run beside the machine than do: nothing is wanting; this page shares no memory; a second worker is
 *  gone; the computer has too few processors; the free cores are too slow; too few are free; or a second worker still
 *  starts, or was not asked for yet. */
export type Why = "" | "memory" | "lost" | "few" | "slower" | "cores" | "waits";

/** The processor core a part asks for. */
export interface Place {
  /** Whether it has one, from now on until it leaves; none where the page is `hidden` in the background. */
  take(hidden: boolean): boolean;
  leave(): void;
}

/** That of a phone with one part: its second worker's alone. */
export const ALONE: Place = { take: () => true, leave: () => undefined };

/** That of one of several where the page said how many run: a core, free or not, but none in the background. */
export const SAID: Place = { take: (hidden) => !hidden, leave: () => undefined };

/** The processor cores for the parts of a phone, `most` by the computer's count. */
export class Cores {
  #most: number;
  #free = 0;
  #why: Why = "waits";
  #at = 0;
  /** The second workers lent, and of them those whose part is out on a core. */
  #lent = new Set<Shows>();
  #out = new Set<Shows>();
  constructor(most: number) {
    this.#most = most;
    warm();
  }

  /** How many parts may be out at once, and why there are no more. */
  get free(): number {
    return Math.min(this.#free, this.#lent.size);
  }
  get why(): Why {
    return this.#why;
  }

  /** `s` is lent: its place, or none where no core is free for any. */
  lend(s: Shows): Place | undefined {
    this.#lent.add(s);
    this.#look();
    if (this.#free === 0) {
      this.back(s);
      return undefined;
    }
    return {
      take: (hidden) => {
        if (hidden) return false;
        if (this.#out.has(s)) return true;
        const may = Math.min(this.#most, this.#lent.size);
        if (this.#out.size >= this.#free && this.#free < may && performance.now() - this.#at > AGAIN_MS) this.#look();
        if (this.#out.size >= this.#free) return false;
        this.#out.add(s);
        return true;
      },
      leave: () => void this.#out.delete(s),
    };
  }

  /** `s` is lent no more. */
  back(s: Shows): void {
    this.#lent.delete(s);
    this.#out.delete(s);
  }

  /** All at work at once: those out are, the others work for nothing beside the worker that calls. */
  #look(): void {
    const home = [...this.#lent].filter((s) => !this.#out.has(s));
    const alone = [...paces([], true), ...home.flatMap((s) => paces([s], false))].map((p) => p.ran);
    const wanting = (n: number): Why => {
      const all = paces(home.slice(0, n), true).map((p) => p.all);
      if (!all.every((p, i) => p > 0 && p >= KEEPS * (alone[i] ?? 0))) return "cores";
      return all.every((p) => p >= LEAST * (all[0] ?? 0)) ? "" : "slower";
    };
    let n = Math.min(home.length, this.#most - this.#out.size);
    let why: Why = n < home.length ? "cores" : "";
    for (let now: Why; n > 0 && (now = wanting(n)) !== ""; n--) why = now;
    this.#why = why;
    this.#free = this.#out.size + Math.max(0, n);
    this.#at = performance.now();
  }
}
