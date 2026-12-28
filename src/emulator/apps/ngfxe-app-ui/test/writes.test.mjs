// SPDX-License-Identifier: MPL-2.0
// Tests of the write log (writes.mjs): each way a worker changes the origin's storage is logged with the file's path, a
// lock given, let go or taken by another context is marked, and what the browser's own calls give is unchanged (`WRITES`,
// over stand-ins of the browser's classes); the changes to one phone's folder after its lock was taken are told from
// those before and from other folders' (`writesOnceTaken`), and a start's hold of the folder is found (`startHeld`). The
// write a worker stands still before is the next after an undone one, whatever way it comes (`STAND_STILL`).
import assert from "node:assert/strict";
import { test } from "node:test";
import { createContext, runInContext } from "node:vm";

import { STAND_STILL, startHeld, WRITES, writesOnceTaken } from "./writes.mjs";

/** A worker's scope with stand-ins of the storage's classes and of the locks. */
function scope() {
  const stolen = Object.assign(new Error("taken"), { name: "AbortError" });
  const self = { Date, String, WeakMap };
  self.self = self;
  createContext(self);
  runInContext(
    `class FileSystemHandle {
       constructor(name, up) { this.name = name; this.up = up; }
       get kind() { return this instanceof self.FileSystemFileHandle ? "file" : "directory"; }
     }
     self.FileSystemSyncAccessHandle = class { write(b) { return b.length; } truncate() {} close() {} };
     self.FileSystemFileHandle = class extends FileSystemHandle {
       async createSyncAccessHandle() { return new self.FileSystemSyncAccessHandle(); }
       async createWritable() { return "a stream"; }
       async move() {}
     };
     self.FileSystemDirectoryHandle = class extends FileSystemHandle {
       async getDirectoryHandle(name) { return new self.FileSystemDirectoryHandle(name, this); }
       async getFileHandle(name) { return new self.FileSystemFileHandle(name, this); }
       async removeEntry() {}
       async resolve(h) { return h.up ? [...(await this.resolve(h.up)), h.name] : []; }
     };
     self.StorageManager = class { async getDirectory() { return new self.FileSystemDirectoryHandle(""); } };
     self.navigator = { storage: new self.StorageManager() };
     self.IDBObjectStore = class { put() { return "a request"; } delete() {} };`,
    self,
  );
  self.LockManager = class {
    async request(name, options, then) {
      if (name.endsWith("/a")) throw stolen;
      return then(options.ifAvailable && name.endsWith("/c") ? null : { name });
    }
  };
  return self;
}

/** The log without its times. */
const plain = (self) => [...self.__writes].map((x) => `${x.op} ${x.file}`);

test("a write is logged with its file's path from the storage's root, a read is not", async () => {
  const self = scope();
  runInContext(WRITES, self);
  const root = await new self.StorageManager().getDirectory();
  const phone = await (await root.getDirectoryHandle("phones")).getDirectoryHandle("a");
  const die = await phone.getFileHandle("die.j0");
  assert.deepEqual(plain(self), []);
  const open = await die.createSyncAccessHandle();
  assert.equal(open.write([1, 2, 3]), 3);
  open.truncate(0);
  assert.equal(await die.createWritable(), "a stream");
  await die.move(phone, "die.j1");
  await phone.removeEntry("die.j1");
  assert.deepEqual(plain(self), [
    "write /phones/a/die.j0",
    "truncate /phones/a/die.j0",
    "write /phones/a/die.j0",
    "move /phones/a/die.j1",
    "remove /phones/a/die.j1",
  ]);
});

test("a write below a folder opened before the log began has its path from the storage's root all the same", async () => {
  const self = scope();
  const root = await new self.StorageManager().getDirectory();
  const phone = await (await root.getDirectoryHandle("phones")).getDirectoryHandle("a");
  const log = await phone.getFileHandle("session.log");
  const open = await log.createSyncAccessHandle();
  runInContext(WRITES, self);
  const rtc = await phone.getFileHandle("rtc.txt");
  (await rtc.createSyncAccessHandle()).write([1]);
  await log.createWritable();
  await (await (await root.getDirectoryHandle("phones")).getDirectoryHandle("b")).removeEntry("rtc.txt");
  assert.deepEqual(plain(self), ["write ?/rtc.txt", "write ?/session.log", "remove ?/phones/b/rtc.txt"]);
  const whole = await self.__written();
  assert.deepEqual(plain(self), ["write /phones/a/rtc.txt", "write /phones/a/session.log", "remove /phones/b/rtc.txt"]);
  assert.equal(writesOnceTaken([...whole], "phones/a").before.length, 2);
  // a file open before the log began does not say which it is
  open.write([1]);
  await self.__written();
  assert.equal(plain(self).at(-1), "write ?");
});

test("IndexedDB's records are logged by their keys, and locks given, let go and taken by another context marked", async () => {
  const self = scope();
  runInContext(WRITES, self);
  // evaluated again in the same worker: logged once all the same
  runInContext(WRITES, self);
  const st = new self.IDBObjectStore();
  assert.equal(st.put([1], "phones/a/media/upp.nor"), "a request");
  st.delete("phones/a/rtc.txt");
  const locks = new self.LockManager();
  assert.equal(
    await locks.request("ngfxe-phone:phones/b", {}, (lock) => `with ${lock.name}`),
    "with ngfxe-phone:phones/b",
  );
  // not free, and asked for only if it is: not given
  assert.equal(await locks.request("ngfxe-phone:phones/c", { ifAvailable: true }, (lock) => lock), null);
  await assert.rejects(
    locks.request("ngfxe-phone:phones/a", {}, () => {}),
    { name: "AbortError" },
  );
  assert.deepEqual(plain(self), [
    "put phones/a/media/upp.nor",
    "delete phones/a/rtc.txt",
    "held ngfxe-phone:phones/b",
    "free ngfxe-phone:phones/b",
    "taken ngfxe-phone:phones/a",
  ]);
});

test("an armed worker stands still before the write after an undone one, whatever woke it and whatever way it came", async () => {
  const self = Object.assign(scope(), { queueMicrotask });
  runInContext(
    `self.IDBDatabase = class {
       transaction() { return { undone: false, abort() { this.undone = true; } }; }
     };`,
    self,
  );
  runInContext(STAND_STILL, self);
  const still = self.__still;
  const write = async () => {
    const st = new self.IDBObjectStore();
    st.transaction = new self.IDBDatabase().transaction("files", "readwrite");
    st.put([1], "phones/a/media/upp.nor");
    await Promise.resolve();
    return st.transaction.undone;
  };
  // the program's own frames: a write begun in its step, and one begun as the transaction before it ended
  const program = { "wasm-function[1]": () => write(), "wasm-function[2]": () => write() };
  const byTimer = () => program["wasm-function[1]"]();
  const byMessage = () => program["wasm-function[1]"]();
  const behindAnother = () => program["wasm-function[2]"]();
  assert.equal(await byTimer(), false);
  still.refuse = true;
  assert.equal(await byTimer(), true);
  assert.equal(await behindAnother(), true, "a way not seen before: undone too, not let through");
  assert.deepEqual([still.armed, still.at, still.undone, still.seen], [true, null, 2, 3]);
  assert.equal(await byMessage(), false);
  assert.deepEqual([still.armed, still.at !== null, still.undone, still.after.length], [false, true, 2, 1]);
  // on again, and not armed: let through as ever
  assert.equal(await behindAnother(), false);
});

const at = (t, op, file) => ({ t, op, file });

test("the changes after the lock was taken are the folder's own, those before and other folders' told apart", () => {
  const log = [
    at(1, "write", "?/phones/a/die.j0"),
    at(2, "taken", "ngfxe-phone:phones/ab"),
    at(3, "write", "?/phones/a/die.j1"),
    at(4, "taken", "ngfxe-phone:phones/a"),
    at(5, "write", "?/recent.toml"),
    at(6, "write", "?/phones/ab/die.j0"),
    at(7, "move", "?/phones/a/prebuilt.tsv"),
    at(8, "free", "ngfxe-change:phones/a"),
    at(9, "remove", "?/phones/a"),
  ];
  const got = writesOnceTaken(log, "phones/a");
  assert.equal(got.taken, 4);
  assert.deepEqual(
    got.before.map((x) => x.t),
    [1, 3],
  );
  assert.deepEqual(
    got.after.map((x) => x.t),
    [7, 9],
  );
  assert.deepEqual(got.meanwhile, []);
  // those before the other page's start held the folder: its own part
  const since = writesOnceTaken(log, "phones/a", 7);
  assert.deepEqual([since.meanwhile, since.after], [[log[6]], [log[8]]]);
  // never taken: every change is before, and none after shows nothing
  assert.deepEqual(writesOnceTaken(log.slice(0, 3), "phones/a"), {
    taken: null,
    before: [log[0], log[2]],
    meanwhile: [],
    after: [],
  });
});

test("a start holds the folder from the change's lock after the phone's, until it is let go", () => {
  const log = [
    // the phones' listing, before the start
    at(1, "held", "ngfxe-change:phones/a"),
    at(2, "free", "ngfxe-change:phones/a"),
    at(3, "held", "ngfxe-phone:phones/a"),
    at(4, "held", "ngfxe-change:phones/ab"),
    at(5, "held", "ngfxe-change:phones/a"),
    at(6, "move", "/ngfxe/phones/a/phone.toml"),
    at(7, "free", "ngfxe-change:phones/a"),
    at(8, "held", "ngfxe-change:phones/a"),
    at(9, "free", "ngfxe-change:phones/a"),
  ];
  assert.deepEqual(startHeld(log, "phones/a"), { from: 5, to: 7 });
  // not started, or not through
  assert.equal(startHeld(log.slice(0, 2), "phones/a"), null);
  assert.equal(startHeld(log.slice(0, 6), "phones/a"), null);
});
