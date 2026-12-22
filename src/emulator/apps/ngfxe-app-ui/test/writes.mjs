// SPDX-License-Identifier: MPL-2.0
// What a page's workers write into the origin's storage, each write with its time: the take-over scene's (owner.mjs), whose
// first page writes nothing more into the phone's folder once another took the phone over. A look at the folder from
// outside misses a write that leaves a file as it was; the log has it, and names the writer.

/** Logs the storage's changes in the worker it is evaluated in, from then on (`self.__writes`: the time, what was done,
 *  the file): writes through a file's handle, files moved and removed, IndexedDB's records put and deleted; and the locks
 *  another context took from the worker (`taken`, the lock's name). A path's part above a folder opened before is `?`. */
export const WRITES = `(() => {
  const self = globalThis;
  if (self.__writes) return;
  const log = (self.__writes = []);
  const say = (op, file) => log.push({ t: Date.now(), op, file: String(file) });
  const paths = new WeakMap();
  const under = (dir, name) => (paths.get(dir) ?? "?") + "/" + name;
  /** \`name\` of \`proto\` replaced by \`f\`, given the browser's own and the call's arguments. */
  const wrap = (proto, name, f) => {
    const own = proto?.[name];
    if (own) proto[name] = function (...a) { return f.call(this, own, a); };
  };
  /** The handle a call gives, its path kept. */
  const known = (path) => async function (own, a) {
    const h = await own.apply(this, a);
    paths.set(h, path(this, a));
    return h;
  };
  const dir = self.FileSystemDirectoryHandle?.prototype;
  const file = self.FileSystemFileHandle?.prototype;
  const open = self.FileSystemSyncAccessHandle?.prototype;
  const records = self.IDBObjectStore?.prototype;
  wrap(self.StorageManager?.prototype, "getDirectory", known(() => ""));
  wrap(dir, "getDirectoryHandle", known((d, a) => under(d, a[0])));
  wrap(dir, "getFileHandle", known((d, a) => under(d, a[0])));
  wrap(file, "createSyncAccessHandle", known((f) => paths.get(f) ?? "?/" + f.name));
  wrap(dir, "removeEntry", function (own, a) { say("remove", under(this, a[0])); return own.apply(this, a); });
  wrap(file, "createWritable", function (own, a) { say("write", paths.get(this) ?? "?/" + this.name); return own.apply(this, a); });
  wrap(file, "move", function (own, a) {
    say("move", a.length > 1 ? under(a[0], a[1]) : (paths.get(this) ?? "?/" + this.name) + " to " + a[0]);
    return own.apply(this, a);
  });
  for (const op of ["write", "truncate"])
    wrap(open, op, function (own, a) { say(op, paths.get(this) ?? "?"); return own.apply(this, a); });
  for (const op of ["put", "add"])
    wrap(records, op, function (own, a) { say(op, a[1] ?? "?"); return own.apply(this, a); });
  for (const op of ["delete", "clear"])
    wrap(records, op, function (own, a) { say(op, a[0] ?? "?"); return own.apply(this, a); });
  wrap(self.LockManager?.prototype, "request", function (own, a) {
    const held = own.apply(this, a);
    held.catch((e) => { if (e?.name === "AbortError") say("taken", a[0]); });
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
  for (const session of workers) all.push(...(await p.evalIn(session, "globalThis.__writes")));
  return all.sort((a, b) => a.t - b.t);
}

/** The changes of `log` to the phone folder `folder` (`phones/<name>`), before and `after` its lock was taken from the page;
 *  `taken`: when that was, null where it never was (every change is then before). */
export function writesOnceTaken(log, folder) {
  const at = log.findIndex((x) => x.op === "taken" && x.file.endsWith(`:${folder}`));
  const inside = (part) => part.filter((x) => x.op !== "taken" && `/${x.file}/`.includes(`/${folder}/`));
  if (at < 0) return { taken: null, before: inside(log), after: [] };
  return { taken: log[at].t, before: inside(log.slice(0, at)), after: inside(log.slice(at + 1)) };
}
