// SPDX-License-Identifier: MPL-2.0
// What a page's workers write into the origin's storage, each write with its time: the take-over scene's (owner.mjs), whose
// first page writes nothing more into the phone's folder once another took the phone over. A look at the folder from
// outside misses a write that leaves a file as it was; the log has it, and names the writer.
import { until } from "../../../../../tools/browser/cdp.mjs";

/** Logs the storage's changes in the worker it is evaluated in, from then on (`self.__writes`: the time, what was done,
 *  the file): writes through a file's handle, files moved and removed, IndexedDB's records put and deleted; and the
 *  worker's locks by their names: given (`held`), let go (`free`), and taken by another context (`taken`). A path's part
 *  above a folder opened before is `?`; `self.__written()` gives the log with those paths whole, as the browser says
 *  where such a folder is. */
export const WRITES = `(() => {
  const self = globalThis;
  if (self.__writes) return;
  const log = (self.__writes = []);
  const paths = new WeakMap();
  // a handle's path: the folder or file opened before the log began that it goes down from, if any, and the rest
  const path = (h) => paths.get(h) ?? { from: h, rest: "" };
  const under = (dir, name) => ({ from: path(dir).from, rest: path(dir).rest + "/" + name });
  const starts = new WeakMap();
  const add = (op, file) => log[log.push({ t: Date.now(), op, file }) - 1];
  const say = (op, { from, rest }) => {
    const own = from?.kind === "file" ? "/" + from.name : "";
    const x = add(op, (from ? "?" + own : "") + rest);
    if (from?.kind) starts.set(x, { from, rest });
  };
  self.__written = async () => {
    // the sound's worklet has no storage, and writes nothing
    if (!self.navigator) return log;
    const root = await self.navigator.storage.getDirectory();
    for (const x of log) {
      const { from, rest } = starts.get(x) ?? {};
      const parts = from ? await root.resolve(from) : null;
      if (parts === null) continue;
      x.file = parts.map((name) => "/" + name).join("") + rest;
      starts.delete(x);
    }
    return log;
  };
  /** \`name\` of \`proto\` replaced by \`f\`, given the browser's own and the call's arguments. */
  const wrap = (proto, name, f) => {
    const own = proto?.[name];
    if (own) proto[name] = function (...a) { return f.call(this, own, a); };
  };
  /** The handle a call gives, its path kept. */
  const known = (where) => async function (own, a) {
    const h = await own.apply(this, a);
    paths.set(h, where(this, a));
    return h;
  };
  const dir = self.FileSystemDirectoryHandle?.prototype;
  const file = self.FileSystemFileHandle?.prototype;
  const open = self.FileSystemSyncAccessHandle?.prototype;
  const records = self.IDBObjectStore?.prototype;
  wrap(self.StorageManager?.prototype, "getDirectory", known(() => ({ from: null, rest: "" })));
  wrap(dir, "getDirectoryHandle", known((d, a) => under(d, a[0])));
  wrap(dir, "getFileHandle", known((d, a) => under(d, a[0])));
  wrap(file, "createSyncAccessHandle", known(path));
  wrap(dir, "removeEntry", function (own, a) { say("remove", under(this, a[0])); return own.apply(this, a); });
  wrap(file, "createWritable", function (own, a) { say("write", path(this)); return own.apply(this, a); });
  wrap(file, "move", function (own, a) {
    const { from, rest } = path(this);
    say("move", a.length > 1 ? under(a[0], a[1]) : { from, rest: rest + " to " + a[0] });
    return own.apply(this, a);
  });
  for (const op of ["write", "truncate"])
    wrap(open, op, function (own, a) { say(op, path(this)); return own.apply(this, a); });
  for (const op of ["put", "add"])
    wrap(records, op, function (own, a) { add(op, String(a[1] ?? "?")); return own.apply(this, a); });
  for (const op of ["delete", "clear"])
    wrap(records, op, function (own, a) { add(op, String(a[0] ?? "?")); return own.apply(this, a); });
  wrap(self.LockManager?.prototype, "request", function (own, a) {
    let given = false;
    const then = (lock) => {
      given = lock !== null;
      if (given) add("held", a[0]);
      return a.at(-1)(lock);
    };
    const held = own.apply(this, [...a.slice(0, -1), then]);
    held.then(
      () => { if (given) add("free", a[0]); },
      (e) => { if (e?.name === "AbortError") add("taken", a[0]); },
    );
    return held;
  });
})()`;

/** How long a worker may take to begin with a script, ms. */
const SCRIPT_MS = 20_000;

/** The worker that runs one of a phone's processors ahead (the core's second.ts): it answers nothing while it serves,
 *  and has nothing to do with the storage. */
const SERVES = /\/worker-second-/;

/** A worker that runs the page's core (`worker-<sum>.js`, `worker-tiku-<sum>.js`), none of a core's own helpers. */
const CORE = /\/worker-(?!second-|maker-|append-)/;

/** `script` evaluated in each worker page `p` has now but the one that answers nothing (`SERVES`): the workers' sessions,
 *  to read them by. A page has one core at a time and ends it before it makes the next, so a core that gives no answer
 *  while the page has a later one is ended, whatever the browser still lists: left out, and said. */
export async function inWorkers(p, script) {
  const workers = p.workers().filter((w) => !SERVES.test(w.url));
  const running = workers.findLastIndex((w) => CORE.test(w.url));
  const sessions = [];
  for (const [i, w] of workers.entries())
    await p.evalIn(w.session, script, { deadline: SCRIPT_MS }).then(
      () => sessions.push(w.session),
      (e) => {
        if (i < running && CORE.test(w.url) && /no answer/.test(e.message)) {
          console.error(`writes.mjs: left out, a core the page has ended: ${w.url} (${e.message})`);
          return;
        }
        const all = workers.map((x) => `${x.type} ${x.url}`).join(", ");
        throw new Error(`${w.type} ${w.url} (of ${all}): ${e.message}`, { cause: e });
      },
    );
  return sessions;
}

/** Stands the worker it is evaluated in still right before it begins to write its phone's state, in the middle of its
 *  step, as a page stands still that the system puts to sleep there: a debugger's stop (the worker's session has the
 *  debugger on, `stillAt`), or, after `self.__stands(ms)`, that long in which the worker does nothing else, told on the
 *  channel `ngfxe-still` as it begins (a browser whose driver has no debugger). Once `self.__still.armed`; `at`: when
 *  it stood still, `on`: when it went on, `seen`: the writes of the state so far, `after`: what was put from the stop
 *  on (the files, or the journal's record by its first letters). In OPFS that is before the journal's record is
 *  written, the first one with blocks of the memory files. In IndexedDB it is before the writing transaction is made,
 *  whose files are known only later: by the way the program came there, the same as with a write of the state before
 *  (`seen` is one at least before it is armed), whatever woke it: a timer or a message. With `refuse` the next write is
 *  undone there, as a full storage undoes one, and it is armed with that; one that comes by a way not seen before while
 *  it is armed is undone too, so the one it stands still before is always the next after an undone one (`undone`: how
 *  many were). `self.__late(nor)`: what the write it stood still before and those after it put into the memory files in
 *  OPFS, as `startHolds` takes it: the blocks of their records, one written again as it was written last (`again`: with
 *  other bytes than before; `nor`: the first file's size; `ngfxe_app_shell::journal`'s format). */
export const STAND_STILL = `(() => {
  const self = globalThis;
  if (self.__still) return;
  const still = (self.__still = { armed: false, refuse: false, ms: 0, at: null, on: null, seen: 0, undone: 0, after: [] });
  // a worklet has no such channel, and is never told to stand still
  let told = null;
  self.__stands = (ms) => {
    still.ms = ms;
    told = new BroadcastChannel("ngfxe-still");
  };
  const wrap = (proto, name, f) => {
    const own = proto?.[name];
    if (own) proto[name] = function (...a) { return f.call(this, own, a); };
  };
  // the journal's records from the one it stood still before on, those with blocks
  let records = null;
  self.__late = async (nor) => {
    const last = new Map();
    for (const r of records ?? []) {
      const v = new DataView(r.buffer);
      const [block, count] = [v.getUint32(20, true), v.getUint32(24, true)];
      const all = Number(v.getBigUint64(12, true));
      for (let k = 0, from = 64 + 4 * count; k < count; k++) {
        const at = v.getUint32(64 + 4 * k, true) * block;
        const n = Math.min(at + block, all) - at;
        const b = r.subarray(from, from + n);
        const had = last.get(at);
        last.set(at, { b, again: had !== undefined && (had.again || had.b.some((x, i) => x !== b[i])) });
        from += n;
      }
    }
    const pieces = [];
    for (const [at, { b, again }] of last) {
      const sum = [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))];
      const file = at < nor ? "nor" : "nand";
      const sha256 = sum.map((x) => x.toString(16).padStart(2, "0")).join("");
      pieces.push({ file, at: at < nor ? at : at - nor, size: b.length, sha256, again });
    }
    return pieces;
  };
  const stop = (b = null) => {
    if (!still.armed) {
      if (b !== null) records?.push(new Uint8Array(b));
      return;
    }
    still.armed = false;
    records = b === null ? null : [new Uint8Array(b)];
    still.at = Date.now();
    still.on = null;
    if (still.ms > 0) {
      told.postMessage(still.at);
      while (Date.now() < still.at + still.ms);
    } else debugger;
    still.on = Date.now();
  };
  const begun = (what) => {
    if (still.at !== null) still.after.push({ t: Date.now(), what });
  };
  const ways = new Set();
  const came = new WeakMap();
  const way = () => {
    const most = Error.stackTraceLimit;
    Error.stackTraceLimit = 60;
    const s = new Error().stack.split("\\n").slice(3);
    Error.stackTraceLimit = most;
    const own = s.filter((x) => x.includes("wasm-function"));
    return (own.length > 0 ? own : s).join("\\n");
  };
  wrap(self.IDBDatabase?.prototype, "transaction", function (own, a) {
    if (a[1] !== "readwrite") return own.apply(this, a);
    const by = way();
    if (ways.has(by)) stop();
    const t = own.apply(this, a);
    came.set(t, by);
    return t;
  });
  wrap(self.IDBObjectStore?.prototype, "put", function (own, a) {
    const path = String(a[1] ?? "");
    if (path.endsWith("/media/upp.nor")) {
      ways.add(came.get(this.transaction));
      still.seen += 1;
      if (still.refuse || still.armed) {
        still.refuse = false;
        still.armed = true;
        still.undone += 1;
        const t = this.transaction;
        queueMicrotask(() => t.abort());
      }
    }
    begun(path);
    return own.apply(this, a);
  });
  wrap(self.FileSystemSyncAccessHandle?.prototype, "write", function (own, a) {
    const b = ArrayBuffer.isView(a[0]) ? a[0] : new Uint8Array(a[0]);
    const head = String.fromCharCode(...new Uint8Array(b.buffer, b.byteOffset, Math.min(4, b.byteLength)));
    if (/^NGJ[23]$/.test(head)) {
      // a record without a block of the memory files says nothing of which state another page starts from
      if (new DataView(b.buffer, b.byteOffset).getUint32(24, true) > 0) stop(b);
      still.seen += 1;
      begun(head);
    }
    return own.apply(this, a);
  });
})()`;

/** Holds the list of the files that came with a phone (`prebuilt.tsv`) on its way into the phone's folder, in the worker it
 *  is evaluated in: once the files worker has sent the list, the storage answers a look for a phone's record, which the
 *  list waits for, only after `go()`, as it does while a whole state is being kept. `self.__list`: the list (`tsv`) and
 *  the looks held back (`held`). */
export const LATE_LIST = `(() => {
  const self = globalThis;
  if (self.__list) return;
  let over = false;
  const list = (self.__list = { tsv: null, held: 0 });
  const gone = new Promise((ok) => { list.go = () => { over = true; ok(); }; });
  const held = (name) => {
    if (over || list.tsv === null || !/(^|\\/)phone\\.toml$/.test(String(name))) return false;
    list.held += 1;
    return true;
  };
  const own = Object.getOwnPropertyDescriptor(self.MessagePort.prototype, "onmessage");
  Object.defineProperty(self.MessagePort.prototype, "onmessage", { ...own, set(f) {
    own.set.call(this, f && ((e) => {
      if (typeof e.data?.prebuilt === "string") list.tsv ??= e.data.prebuilt;
      f.call(this, e);
    }));
  } });
  const dir = self.FileSystemDirectoryHandle?.prototype;
  const find = dir?.getFileHandle;
  if (find) dir.getFileHandle = async function (...a) {
    const found = find.apply(this, a);
    if (held(a[0])) await Promise.allSettled([found, gone]);
    return found;
  };
  const records = self.IDBObjectStore?.prototype;
  const get = records?.get;
  if (get) records.get = function (...a) {
    const r = get.apply(this, a);
    if (held(a[0])) Object.defineProperty(r, "onsuccess", { set: (f) => {
      r.addEventListener("success", (e) => { gone.then(() => f.call(r, e)); });
    } });
    return r;
  };
})()`;

/** Page `p`'s workers holding a phone's list back from now on (`LATE_LIST`): their sessions. */
export const holdList = (p) => inWorkers(p, LATE_LIST);

/** The list the `workers` (`holdList`) of page `p` hold back: its words and the looks held, null until there is one; with
 *  `go`, let on its way. */
export async function heldList(p, workers, { go = false } = {}) {
  for (const session of workers) {
    const list = await p.evalIn(
      session,
      `(() => {
        const l = globalThis.__list;
        if (!l?.held) return null;
        if (${go}) l.go();
        return { tsv: l.tsv, held: l.held };
      })()`,
    );
    if (list) return list;
  }
  return null;
}

/** Page `p`'s workers logging their writes from now on (`WRITES`): their sessions. */
export const logWrites = (p) => inWorkers(p, WRITES);

/** Has the worker it is evaluated in hear `ms` later that another page took a lock it holds, as one does whose next step
 *  comes before the news. A lock asked for before stays as it was. */
const hearLate = (ms) => `(() => {
  const locks = globalThis.LockManager?.prototype;
  if (!locks || locks.__late) return;
  locks.__late = true;
  const own = locks.request;
  locks.request = function (...a) {
    return own.apply(this, a).catch(async (e) => {
      if (e?.name === "AbortError") await new Promise((ok) => setTimeout(ok, ${ms}));
      throw e;
    });
  };
})()`;

/** Page `p`'s workers, those it has and those it makes from now on, hear `ms` late that a lock was taken (`hearLate`);
 *  over the DevTools (`cdp`). No answer is waited for: the page may be ending one of them. */
export function hearsLate(p, cdp, ms) {
  const tell = (session) => cdp.send("Runtime.evaluate", { expression: hearLate(ms) }, session).catch(() => {});
  // `openPage`'s own listener comes first: a worker just made is one of the page's by now, and runs
  cdp.on((msg) => {
    const session = msg.method === "Target.attachedToTarget" ? msg.params.sessionId : null;
    if (session !== null && p.workers().some((w) => w.session === session)) void tell(session);
  });
  for (const w of p.workers()) void tell(w.session);
}

/** Page `p`'s worker that keeps its phone's state, made to stand still right before it writes that state
 *  (`STAND_STILL`), once it was seen to write it, 30 s at most: by the debugger over `cdp`, or for `ms` where the
 *  browser's driver has none. `arm()`: the next such write stands still, with `undo` (IndexedDB) the next after one that
 *  is undone, so it has every file of the phone's state in it; `at()`: when it did, null until then; `go()`: on again
 *  (returns once it is); `after()`: what was put from the stop on, when it went on and how many writes were undone;
 *  `late(nor)`: what the write it stood still before and those after it put into the memory files (OPFS). */
export async function stillAt(p, cdp, ms) {
  const sessions = await inWorkers(p, STAND_STILL);
  const read = (session) => p.evalIn(session, "globalThis.__still");
  const session = await until(
    async () => {
      for (const x of sessions) if ((await read(x))?.seen > 0) return x;
      return null;
    },
    30000,
    "a write of the phone's state in page A's worker",
  );
  // told by the browser, or by the worker before it stops: one that stands still answers no question
  let at = null;
  if (cdp) {
    cdp.on((msg) => {
      if (msg.method === "Debugger.paused" && msg.sessionId === session) at = Date.now();
    });
    await cdp.send("Debugger.enable", {}, session);
  } else {
    await p.evalIn(session, `globalThis.__stands(${ms})`);
    await p.eval(`(() => {
      const told = (window.__told = new BroadcastChannel("ngfxe-still"));
      told.onmessage = (e) => { window.__stillAt = e.data; };
    })()`);
  }
  return {
    arm: async (undo = false) => {
      at = null;
      if (!cdp) await p.eval("void (window.__stillAt = null)");
      await p.evalIn(session, `void (globalThis.__still.${undo ? "refuse" : "armed"} = true)`);
    },
    at: () => (cdp ? at : p.eval("window.__stillAt")),
    go: async () => {
      if (cdp) await cdp.send("Debugger.resume", {}, session);
      // it answers once its time is over
      else await until(async () => (await read(session)).on, 2 * ms, "page A's worker going on");
    },
    after: async () => {
      const { on, after, undone } = await read(session);
      return { on, after, undone };
    },
    late: (nor) => p.evalIn(session, `globalThis.__late(${nor})`),
  };
}

/** What the last start of the phone in `folder` began with, as its replay's copy has it (`start.nor`, `start.nand`,
 *  packed or not), held to `pieces` of the two memory files (each one's `file`, where it lies, its size and SHA-256):
 *  the copy's folder, how many pieces of each file it holds, and those it does not. `p`: a page of the app, which reads
 *  the storage itself. */
export function startHolds(p, folder, idb, pieces) {
  return p.eval(`(async () => {
    const [folder, pieces] = ${JSON.stringify([`${folder}/replays`, pieces])};
    let names, read;
    let db = null;
    if (${idb}) {
      const done = (r) => new Promise((ok, no) => { r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
      db = await done(indexedDB.open("ngfxe"));
      const files = () => db.transaction("files").objectStore("files");
      const keys = (await done(files().getAllKeys())).filter((k) => typeof k === "string" && k.startsWith(folder + "/"));
      names = [...new Set(keys.map((k) => k.slice(folder.length + 1).split("/")[0]))];
      read = async (name) => (await done(files().get(folder + "/" + name))) ?? null;
    } else {
      let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
      for (const x of folder.split("/")) d = await d.getDirectoryHandle(x);
      names = [];
      for await (const name of d.keys()) names.push(name);
      read = async (name) => {
        const [dir, file] = name.split("/");
        const h = await (await d.getDirectoryHandle(dir)).getFileHandle(file).catch(() => null);
        return h && (await h.getFile());
      };
    }
    const last = Math.max(...names.filter((n) => /^\\d+$/.test(n)).map(Number));
    const out = { replay: last, nor: 0, nand: 0, other: [] };
    for (const file of ["nor", "nand"]) {
      const packed = await read(last + "/start." + file + ".gz");
      const copy = packed ?? (await read(last + "/start." + file));
      let whole = copy && new Blob([copy]).stream();
      if (packed) whole = whole.pipeThrough(new DecompressionStream("gzip"));
      const b = whole && new Uint8Array(await new Response(whole).arrayBuffer());
      for (const x of pieces.filter((x) => x.file === file)) {
        const sum = b && [...new Uint8Array(await crypto.subtle.digest("SHA-256", b.subarray(x.at, x.at + x.size)))];
        if (sum && sum.map((y) => y.toString(16).padStart(2, "0")).join("") === x.sha256) out[file] += 1;
        else out.other.push({ ...x, copy: b?.length ?? null });
      }
    }
    db?.close();
    return out;
  })()`);
}

/** What the `workers` (`logWrites`) of page `p` logged so far, in the order of time. */
export async function loggedWrites(p, workers) {
  const all = [];
  for (const session of workers) all.push(...(await p.evalIn(session, "globalThis.__written()")));
  return all.sort((a, b) => a.t - b.t);
}

/** What is logged of a lock, not of a file. */
const LOCK = ["held", "free", "taken"];

/** The changes of `log` to the phone folder `folder` (`phones/<name>`): `before` its lock was taken from the page,
 *  `meanwhile`, up to `from` (the time the other page's start held the folder, `startHeld`; none without it), and `after`;
 *  `taken`: when it was taken, null where it never was (every change is then before). */
export function writesOnceTaken(log, folder, from = null) {
  const at = log.findIndex((x) => x.op === "taken" && x.file === `ngfxe-phone:${folder}`);
  const inside = (part) => part.filter((x) => !LOCK.includes(x.op) && `/${x.file}/`.includes(`/${folder}/`));
  if (at < 0) return { taken: null, before: inside(log), meanwhile: [], after: [] };
  const since = inside(log.slice(at + 1));
  const early = (x) => from !== null && x.t <= from;
  return {
    taken: log[at].t,
    before: inside(log.slice(0, at)),
    meanwhile: since.filter(early),
    after: since.filter((x) => !early(x)),
  };
}

/** When a start of the phone in `folder` held the folder, by the `log` of the page that started it: `from` the change's
 *  lock given after the phone's, `to` its last file written and that lock let go; null as long as either is not there. */
export function startHeld(log, folder) {
  const next = (at, op, what) => {
    const i = at < 0 ? -1 : log.slice(at).findIndex((x) => x.op === op && x.file === `ngfxe-${what}:${folder}`);
    return i < 0 ? -1 : at + i;
  };
  const from = next(next(0, "held", "phone"), "held", "change");
  const to = next(from, "free", "change");
  return to < 0 ? null : { from: log[from].t, to: log[to].t };
}
