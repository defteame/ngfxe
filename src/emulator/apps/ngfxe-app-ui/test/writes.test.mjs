// SPDX-License-Identifier: MPL-2.0
// Tests of the write log (writes.mjs): each way a worker changes the origin's storage is logged with the file's path, a
// lock another context takes is marked, and what the browser's own calls give is unchanged (`WRITES`, over stand-ins of
// the browser's classes); the changes to one phone's folder after its lock was taken are told from those before and from
// other folders' (`writesOnceTaken`).
import assert from "node:assert/strict";
import { test } from "node:test";
import { createContext, runInContext } from "node:vm";

import { WRITES, writesOnceTaken } from "./writes.mjs";

/** A worker's scope with stand-ins of the storage's classes and of the locks. */
function scope() {
  const stolen = Object.assign(new Error("taken"), { name: "AbortError" });
  const self = { Date, String, WeakMap };
  self.self = self;
  createContext(self);
  runInContext(
    `class FileSystemHandle { constructor(name) { this.name = name; } }
     self.FileSystemSyncAccessHandle = class { write(b) { return b.length; } truncate() {} close() {} };
     self.FileSystemFileHandle = class extends FileSystemHandle {
       async createSyncAccessHandle() { return new self.FileSystemSyncAccessHandle(); }
       async createWritable() { return "a stream"; }
       async move() {}
     };
     self.FileSystemDirectoryHandle = class extends FileSystemHandle {
       async getDirectoryHandle(name) { return new self.FileSystemDirectoryHandle(name); }
       async getFileHandle(name) { return new self.FileSystemFileHandle(name); }
       async removeEntry() {}
     };
     self.StorageManager = class { async getDirectory() { return new self.FileSystemDirectoryHandle(""); } };
     self.IDBObjectStore = class { put() { return "a request"; } delete() {} };`,
    self,
  );
  self.LockManager = class {
    request(name) {
      return name.endsWith("/a") ? Promise.reject(stolen) : Promise.resolve("held");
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

test("a folder opened before the log began leaves its own name out, and the phone's folder is still in the path", async () => {
  const self = scope();
  const root = await new self.StorageManager().getDirectory();
  runInContext(WRITES, self);
  const phone = await (await root.getDirectoryHandle("phones")).getDirectoryHandle("a");
  (await (await phone.getFileHandle("rtc.txt")).createSyncAccessHandle()).write([1]);
  assert.deepEqual(plain(self), ["write ?/phones/a/rtc.txt"]);
  assert.equal(writesOnceTaken([...self.__writes], "phones/a").before.length, 1);
});

test("IndexedDB's records are logged by their keys, and a lock taken by another context is marked", async () => {
  const self = scope();
  runInContext(WRITES, self);
  // evaluated again in the same worker: logged once all the same
  runInContext(WRITES, self);
  const st = new self.IDBObjectStore();
  assert.equal(st.put([1], "phones/a/media/upp.nor"), "a request");
  st.delete("phones/a/rtc.txt");
  const locks = new self.LockManager();
  assert.equal(await locks.request("ngfxe-phone:phones/b"), "held");
  await assert.rejects(locks.request("ngfxe-phone:phones/a"), { name: "AbortError" });
  assert.deepEqual(plain(self), [
    "put phones/a/media/upp.nor",
    "delete phones/a/rtc.txt",
    "taken ngfxe-phone:phones/a",
  ]);
});

test("the changes after the lock was taken are the folder's own, those before and other folders' told apart", () => {
  const at = (t, op, file) => ({ t, op, file });
  const log = [
    at(1, "write", "?/phones/a/die.j0"),
    at(2, "taken", "ngfxe-phone:phones/ab"),
    at(3, "write", "?/phones/a/die.j1"),
    at(4, "taken", "ngfxe-phone:phones/a"),
    at(5, "write", "?/recent.toml"),
    at(6, "write", "?/phones/ab/die.j0"),
    at(7, "move", "?/phones/a/prebuilt.tsv"),
    at(8, "remove", "?/phones/a"),
  ];
  const got = writesOnceTaken(log, "phones/a");
  assert.equal(got.taken, 4);
  assert.deepEqual(
    got.before.map((x) => x.t),
    [1, 3],
  );
  assert.deepEqual(
    got.after.map((x) => x.t),
    [7, 8],
  );
  // never taken: every change is before, and none after shows nothing
  assert.deepEqual(writesOnceTaken(log.slice(0, 3), "phones/a"), {
    taken: null,
    before: [log[0], log[2]],
    after: [],
  });
});
