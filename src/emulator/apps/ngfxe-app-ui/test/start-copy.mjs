// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `start-copy-cut` scene: a page closed while its core writes the copy a session keeps of the memory it starts
// from (`replays/<n>/start.nor` and the media beside it), then the phone started in another page. The phone comes from
// its own kept memory, whole, and no part of a copy lies where a start or a snapshot would take it. What the cut left of
// a file on its way goes as the app is opened a minute later or more (a younger one may be another tab's). The page, the
// die's phone and the page's address are the harness's (`h`: e2e.mjs's `page`, `importDie` and `at`).
import { openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { powerOn, state, stop } from "./drive.mjs";
import { openApp, startCard } from "./owner.mjs";
import { inWorkers, startHolds } from "./writes.mjs";

/** Stands the worker it is evaluated in still in the middle of a copy (a debugger's stop, `Debugger.enable` first),
 *  once `self.__cut.armed` names one. `copy`: the `skip`th file of a megabyte or more after that, half of it written in
 *  OPFS, its record put and the transaction open in IndexedDB. `packing`: a temporary written in pieces, its third
 *  written. */
const CUT = `(() => {
  const self = globalThis;
  if (self.__cut) return;
  const cut = (self.__cut = { armed: null, skip: 0 });
  const wrap = (proto, name, f) => {
    const own = proto?.[name];
    if (own) proto[name] = function (...a) { return f.call(this, own, a); };
  };
  // the open temporaries, each with the pieces written so far
  const pieces = new WeakMap();
  const temporaries = new WeakSet();
  wrap(self.FileSystemDirectoryHandle?.prototype, "getFileHandle", async function (own, a) {
    const h = await own.apply(this, a);
    if (this.name === ".writing") temporaries.add(h);
    return h;
  });
  wrap(self.FileSystemFileHandle?.prototype, "createSyncAccessHandle", async function (own, a) {
    const open = await own.apply(this, a);
    if (temporaries.has(this)) pieces.set(open, 0);
    return open;
  });
  const due = () => cut.armed === "copy" && cut.skip-- === 0;
  wrap(self.FileSystemSyncAccessHandle?.prototype, "write", function (own, a) {
    const b = ArrayBuffer.isView(a[0]) ? a[0] : new Uint8Array(a[0]);
    if (b.byteLength >= 1 << 20 && due()) {
      cut.armed = null;
      const half = own.call(this, new Uint8Array(b.buffer, b.byteOffset, b.byteLength >> 1), a[1]);
      debugger;
      const rest = new Uint8Array(b.buffer, b.byteOffset + half, b.byteLength - half);
      return half + own.call(this, rest, { at: (a[1]?.at ?? 0) + half });
    }
    const n = own.apply(this, a);
    if (pieces.has(this) && b.byteLength > 0) {
      const so = pieces.get(this) + 1;
      pieces.set(this, so);
      if (cut.armed === "packing" && so === 3) {
        cut.armed = null;
        debugger;
      }
    }
    return n;
  });
  wrap(self.IDBObjectStore?.prototype, "put", function (own, a) {
    const r = own.apply(this, a);
    if (/\\/replays\\/\\d+\\/start\\.(nor|nand)(\\.gz)?$/.test(String(a[1])) && due()) {
      cut.armed = null;
      debugger;
    }
    return r;
  });
})()`;

/** Page `p`'s workers ready to stand still in the middle of a copy (`CUT`): `arm(what, skip)`, and `still()`, true once
 *  one does. */
async function cuts(p, cdp) {
  const sessions = await inWorkers(p, CUT);
  let still = false;
  // told by the browser: a worker that stands still answers no question
  cdp.on((msg) => {
    if (msg.method === "Debugger.paused" && sessions.includes(msg.sessionId)) still = true;
  });
  for (const session of sessions) await cdp.send("Debugger.enable", {}, session);
  return {
    arm: async (what, skip = 0) => {
      for (const s of sessions)
        await p.evalIn(s, `void Object.assign(__cut, ${JSON.stringify({ armed: what, skip })})`);
    },
    still: () => still || null,
  };
}

/** What lies of the phone in `folder` in the origin's storage: its memory files and its SIM card (`media/…`), and each
 *  copy of a start's memory by its place (`replays/…`), all by size and SHA-256, a packed one's of what it unpacks to
 *  (`null`: it does not); `parts`: the whole files on their way into place, in OPFS, each one's name, size and time. */
function lies(p, folder, idb) {
  return p.eval(
    `(async () => {
    const folder = ${JSON.stringify(folder)};
    const wanted = /^(media\\/upp\\.(nor|nand|sim)|replays\\/\\d+\\/start\\.(nor|nand)(\\.gz)?)$/;
    const out = { files: {}, parts: [] };
    const all = [];
    if (${idb}) {
      const done = (r) => new Promise((ok, no) => { r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
      const db = await done(indexedDB.open("ngfxe"));
      const files = () => db.transaction("files").objectStore("files");
      for (const k of await done(files().getAllKeys()))
        if (typeof k === "string" && k.startsWith(folder + "/")) {
          const name = k.slice(folder.length + 1);
          if (wanted.test(name)) all.push([name, new Uint8Array(await done(files().get(k)))]);
        }
      db.close();
    } else {
      const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
      const walk = async (d, at) => {
        for await (const [name, h] of d.entries()) {
          if (h.kind === "directory") await walk(h, at + name + "/");
          else if (wanted.test(at + name)) all.push([at + name, await (await h.getFile()).arrayBuffer()]);
        }
      };
      let d = root;
      for (const x of folder.split("/")) d = await d.getDirectoryHandle(x);
      await walk(d, "");
      const writing = await root.getDirectoryHandle(".writing").catch(() => null);
      if (writing)
        for await (const [name, h] of writing.entries()) {
          const f = await h.getFile();
          out.parts.push({ name, size: f.size, at: f.lastModified });
        }
    }
    // a file read whole first: a stream of one that is replaced meanwhile may never end
    const unpacked = async (bytes) => {
      const gzip = new DecompressionStream("gzip");
      const to = gzip.writable.getWriter();
      void to.write(bytes).then(() => to.close()).catch(() => {});
      return new Response(gzip.readable).arrayBuffer().catch(() => null);
    };
    for (const [name, bytes] of all) {
      const b = name.endsWith(".gz") ? await unpacked(bytes) : bytes;
      const sum = b && [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))];
      out.files[name] = b && { size: b.byteLength, sha256: sum.map((x) => x.toString(16).padStart(2, "0")).join("") };
    }
    return out;
  })()`,
    { deadline: 60000 },
  );
}

/** The files of `l` (`lies`) under `at`, by name. */
const of = (l, at) =>
  Object.entries(l.files)
    .filter(([f]) => f.startsWith(at))
    .sort(([x], [y]) => (x < y ? -1 : 1));

/** How old a part a cut left is before the app removes it as it opens (`STALE_MS`, the storage's), and a moment, ms. */
const STALE_MS = 60_000 + 3000;

/** The scene (--die: any phone's). The page is closed in the middle of the copy's writing as the phone starts, in the
 *  middle of its second memory file's copy where the phone has one, and in OPFS in the middle of the packing after a
 *  stop. */
export async function startCopyCut(h) {
  const { b, p: first, errors } = await h.page();
  let p = first;
  const rounds = {};
  try {
    const made = await h.importDie(p);
    const run = await powerOn(p, 1);
    const folder = run.phone.folder.replace(/^this browser's /, "");
    const idb = String(run.storage ?? "").includes("IndexedDB");
    // a page of the origin without the app reads the storage: it opens nothing there and tidies nothing
    const look = await openPage(b.cdp, new URL("appearance.js", h.at).href);
    const home = async () => {
      await stop(p);
      await until(async () => ((await state(p))?.closing === false ? true : null), 150000, "the phone's files written");
    };
    /** The parts the cuts left, by name. */
    const cutOff = new Set();
    const onTheWay = (l) => l.parts.filter((x) => !cutOff.has(x.name));
    /** What lies there once no copy waits for its packing and nothing is on its way but what a cut left. */
    const settled = async () => {
      let last = null;
      const done = until(
        async () => {
          last = await lies(look, folder, idb).catch((e) => String(e?.message ?? e));
          if (typeof last === "string") return null;
          return onTheWay(last).length === 0 && of(last, "replays/").every(([f]) => f.endsWith(".gz")) ? last : null;
        },
        90000,
        "every copy packed",
      );
      return done.catch((e) => {
        throw new Error(`${e.message}; there last: ${JSON.stringify(last).slice(0, 2000)}`, { cause: e });
      });
    };
    await sleep(3000);
    await home();
    const { name } = (await state(p)).phones.find((x) => x.key === made.key);
    const nand = "media/upp.nand" in (await settled()).files;
    for (const what of ["copy", ...(nand ? ["second"] : []), ...(idb ? [] : ["packing"])]) {
      let before = await settled();
      const cut = await cuts(p, b.cdp);
      if (what === "packing") {
        await powerOn(p, 1, name);
        await sleep(3000);
        await cut.arm("packing");
        await home();
      } else {
        await cut.arm("copy", what === "second" ? 1 : 0);
        await startCard(p, name);
      }
      await until(async () => cut.still(), 60000, `the page still in the middle of the copy (${what})`);
      if (what === "packing") before = await lies(look, folder, idb);
      await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
      await until(
        () => look.eval(`navigator.locks.query().then((q) => q.held.length === 0 || null)`),
        30000,
        "the closed page's locks gone",
      );
      const left = await lies(look, folder, idb);
      const parts = onTheWay(left);
      for (const x of parts) cutOff.add(x.name);
      p = await openApp(b, h.at, errors);
      const again = await powerOn(p, 1, name);
      const memory = of(before, "media/").filter(([f]) => !f.endsWith(".sim"));
      const whole = memory.map(([f, x]) => ({ file: f.split(".").at(-1), at: 0, ...x }));
      const from = await startHolds(look, folder, idb, whole);
      await sleep(3000);
      await home();
      const after = await settled();
      // each copy there is of a memory file's size, read to its end
      const wholeOnes = (l) =>
        of(l, "replays/").every(([f, x]) => x?.size === whole.find((w) => f.includes(`/start.${w.file}`))?.size);
      const checks = {
        in_the_middle: idb || parts.some((x) => x.size > 0 && whole.every((w) => w.size !== x.size)),
        memory_as_it_was: JSON.stringify(of(left, "media/")) === JSON.stringify(of(before, "media/")),
        no_part_in_place: wholeOnes(left),
        starts: again.phone.state === "running",
        from_its_own_memory: whole.length > 0 && from.other.length === 0 && from.nor + from.nand === whole.length,
        copies_whole: wholeOnes(after) && of(after, "replays/").length >= whole.length,
      };
      rounds[what] = { checks, from, before, left, after };
    }
    // the app opened once more, the youngest part old enough
    let { parts } = await lies(look, folder, idb);
    if (parts.length > 0) {
      await sleep(Math.max(0, Math.max(...parts.map((x) => x.at)) + STALE_MS - Date.now()));
      await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
      p = await openApp(b, h.at, errors);
      const gone = until(
        // a part that goes as it is read: looked at again
        async () => {
          parts = (await lies(look, folder, idb).catch(() => null))?.parts ?? parts;
          return parts.length === 0 ? true : null;
        },
        30000,
        "the parts the cuts left gone",
      );
      await gone.catch(() => null);
    }
    const checks = { no_errors: errors.length === 0, what_the_cuts_left_goes: parts.length === 0 };
    for (const [what, r] of Object.entries(rounds))
      for (const [check, ok] of Object.entries(r.checks)) checks[`${what}_${check}`] = ok;
    return { ok: Object.values(checks).every(Boolean), checks, storage: run.storage, rounds, parts, errors };
  } catch (e) {
    const s = await state(p).catch(() => null);
    throw new Error(`${e.message}; ${JSON.stringify({ phone: s?.phone, message: s?.message, rounds })}`, { cause: e });
  } finally {
    await b.close();
  }
}
