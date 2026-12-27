// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scene of what the core keeps of its reads of the browser's database (`?store=idb`): nothing. A die is
// imported and its phone started and stopped twice; counted in the core's worker are every file read meanwhile and
// every handler set on a request, and how many of them are still there once the engine has cleared what nobody holds.
// A handler left behind holds its promise, and in WebKit the promise's value with it: a whole file for each read, the
// images at the start and the replay log again at each of its writes for as long as the phone runs.
//
// The page, the die's phone and the address are the harness's (`h`); the driving is drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { guestWait, powerOn, state, stop } from "./drive.mjs";

/** In a worker (or the sound's worklet, which has no `self` and no database): from now on every object a read of the
 * database gives, by its file's name, and every handler set on a request, by its kind; both held weakly. */
const COUNT = `(() => {
  if (globalThis.__read || typeof IDBObjectStore === "undefined") return;
  globalThis.__read = [];
  globalThis.__set = [];
  const get = IDBObjectStore.prototype.get;
  IDBObjectStore.prototype.get = function (key) {
    const asked = get.call(this, key);
    asked.addEventListener("success", () => {
      const file = asked.result;
      if (file instanceof Object) globalThis.__read.push([String(key).split("/").pop(), new WeakRef(file)]);
    });
    return asked;
  };
  for (const kind of ["onsuccess", "onerror"]) {
    const own = Object.getOwnPropertyDescriptor(IDBRequest.prototype, kind);
    Object.defineProperty(IDBRequest.prototype, kind, {
      ...own,
      set(handler) {
        if (handler) globalThis.__set.push([kind, new WeakRef(handler)]);
        own.set.call(this, handler);
      },
    });
  }
})()`;

/** In a worker: how many files were read and handlers set, and the names of those still there. */
const HELD = `(() => {
  const there = (all) => (all ?? []).filter(([, x]) => x.deref() !== undefined).map(([name]) => name);
  return {
    read: globalThis.__read?.length ?? 0,
    set: globalThis.__set?.length ?? 0,
    held: [...there(globalThis.__read), ...there(globalThis.__set)],
  };
})()`;

export async function storageHeld(h) {
  const { b, p, errors } = await h.page({ at: h.idb });
  const count = async () => {
    for (const { session } of p.workers()) await p.evalIn(session, COUNT);
  };
  /** Every worker's count, after its engine has cleared what nobody holds. */
  const counted = async () => {
    const out = { read: 0, set: 0, held: [] };
    for (const { session } of p.workers()) {
      await b.cdp.send("HeapProfiler.collectGarbage", {}, session);
      const w = await p.evalIn(session, HELD);
      out.read += w.read;
      out.set += w.set;
      out.held.push(...w.held);
    }
    return out;
  };
  try {
    await until(async () => ((await state(p))?.phase === "ready" ? true : null), 60000, "Home");
    await count();
    const made = await h.importDie(p);
    const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;
    for (let i = 0; i < 2; i++) {
      await powerOn(p, 1, name);
      await count(); // a worker the start made
      await guestWait(p, 0, 12000);
      await stop(p);
      await until(
        async () => {
          const s = await state(p);
          return s && !s.phone.open && s.closing === false ? s : null;
        },
        150000,
        "the phone stopped and written",
      );
    }
    // what a read under way still needs goes with it: a few looks, not one
    let last = await counted();
    for (let i = 0; i < 5 && last.held.length > 0; i++) {
      await sleep(1000);
      last = await counted();
    }
    const checks = {
      files_read: last.read >= 10 && last.set >= last.read,
      none_still_held: last.held.length === 0,
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, ...last, errors };
  } finally {
    await b.close();
  }
}
