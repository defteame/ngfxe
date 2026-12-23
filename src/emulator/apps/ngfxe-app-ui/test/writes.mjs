// SPDX-License-Identifier: MPL-2.0
// What a page's workers write into the origin's storage, each write with its time: the take-over scene's (owner.mjs), whose
// first page writes nothing more into the phone's folder once another took the phone over. A look at the folder from
// outside misses a write that leaves a file as it was; the log has it, and names the writer.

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

/** `script` evaluated in each worker page `p` has now: the workers' sessions, to read them by. `p.workers()` later has the
 *  workers of the pages opened after `p` too, and none that has ended. */
async function inWorkers(p, script) {
  const sessions = p.workers().map((w) => w.session);
  for (const session of sessions) await p.evalIn(session, script);
  return sessions;
}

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
