// SPDX-License-Identifier: MPL-2.0
// Web Locks for Node 22, which has none: the part of `navigator.locks` the web core and the page use (`request` with
// `ifAvailable` or `steal`, `query`), exclusive locks alone, for the tests that run two cores as two tabs. As the
// standard has it: a request is answered on a later turn of the event loop; a lock is held until what its callback
// returned settles; a lock stolen is let go at once, its request ends in an `AbortError`, and what its callback returned
// is waited for no more; those who wait get it in the order they asked.

/** One request for a lock, waiting or holding it. */
interface Held {
  name: string;
  /** Ends its request in an `AbortError`: stolen. */
  steal: () => void;
}

type Callback = (lock: { name: string; mode: "exclusive" } | null) => unknown;

/** Puts the stand-in where the core looks (`navigator.locks`); `granted` is told of each lock as it is given. */
export function installLocks(granted: (name: string) => void = () => undefined): void {
  const held = new Map<string, Held>();
  const waiting = new Map<string, (() => void)[]>();
  const turn = () => new Promise<void>((ok) => setImmediate(ok));

  /** `mine` let go, where it still has its lock: the first who waits gets it. */
  const release = (mine: Held) => {
    if (held.get(mine.name) !== mine) return;
    held.delete(mine.name);
    waiting.get(mine.name)?.shift()?.();
  };

  async function request(name: string, a: { ifAvailable?: boolean; steal?: boolean } | Callback, b?: Callback) {
    const options = typeof a === "function" ? {} : a;
    const callback = typeof a === "function" ? a : b;
    if (callback === undefined) throw new TypeError("no callback");
    await turn();
    if (options.ifAvailable && held.has(name)) return callback(null);
    if (options.steal) {
      const before = held.get(name);
      held.delete(name);
      before?.steal();
    }
    while (held.has(name)) {
      await new Promise<void>((ok) => {
        const all = waiting.get(name) ?? [];
        all.push(ok);
        waiting.set(name, all);
      });
    }
    let stolen: (e: DOMException) => void = () => undefined;
    const taken = new Promise<never>((_, fail) => {
      stolen = fail;
    });
    const mine: Held = {
      name,
      steal: () => {
        stolen(new DOMException("Lock broken by another request with the 'steal' option.", "AbortError"));
      },
    };
    held.set(name, mine);
    granted(name);
    try {
      return await Promise.race([Promise.resolve(callback({ name, mode: "exclusive" })), taken]);
    } finally {
      release(mine);
    }
  }

  const locks = {
    request,
    async query() {
      await turn();
      return { held: [...held.keys()].map((name) => ({ name, mode: "exclusive" })), pending: [] };
    },
  };
  Object.defineProperty(globalThis.navigator, "locks", { value: locks, configurable: true });
}
