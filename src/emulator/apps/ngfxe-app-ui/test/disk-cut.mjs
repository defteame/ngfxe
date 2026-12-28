// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `disk-cut` scene (`--die` a phone's with a DiskOnChip, its file beside it as `final.nand`): a page closed
// while its core writes the DiskOnChip's file whole. That file is too long for a record of the kept memory's journal, so
// the state that goes with it is committed in a record that holds only once the file is there
// (`ngfxe_app_shell::journal`). The page is closed at three moments, each in a start of its own: with the file half
// written beside the old one (`written`); once it took the old one's place, before the state's blocks reach the die
// (`there`); and between the two, with the old one emptied and the new one, whole, about to take its place (`emptied`).
// The app opened again has the state before at the first and the new one at the others, die, disk, SIM card and clock of
// one moment, and the phone starts from it.
//
// A phone writes to that file's end 16 MiB before it writes it whole: the scene fills it to that with blocks as they are
// already, which leaves the chip's contents alone (docs/formats/diskonchip.md). What is kept is read by the scene's own
// readers (`./kept-reads.mjs`), from a page of the origin without the app, which opens and tidies nothing there.
import { openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { powerOn, state, stop, untilMachine } from "./drive.mjs";
import { committedIn } from "./kept.mjs";
import { READS } from "./kept-reads.mjs";
import { openApp } from "./owner.mjs";
import { inWorkers } from "./writes.mjs";

/** Where the page is closed, in turn. */
const CUTS = ["written", "there", "emptied"];
/** What a phone adds at the file's end before it writes the file whole (`ngfxe_card::disk::ADDED_MAX`). */
const ADDED_MAX = 16 << 20;
/** How long a start may take to write to its disk, ms of the phone's time and of the wall. */
const FIRST_WRITE = { guest: 300_000, wall: 60 * 60_000 };
/** How long a phone runs before it is stopped, ms of its time. */
const RUN_MS = 3000;

/** Stands the worker it is evaluated in still (a debugger's stop, `Debugger.enable` first) once `self.__cut.at` names
 *  one of `CUTS`: before a record that needs a file is written, then there. */
const CUT = `(() => {
  const self = globalThis;
  if (self.__cut) return;
  const reads = ${READS};
  // \`due\`: the length of the file the record needs
  const cut = (self.__cut = { at: null, due: null });
  const wrap = (proto, name, f) => {
    const own = proto?.[name];
    if (own) proto[name] = function (...a) { return f.call(this, own, a); };
  };
  wrap(self.FileSystemSyncAccessHandle?.prototype, "write", function (own, a) {
    const b = ArrayBuffer.isView(a[0]) ? new Uint8Array(a[0].buffer, a[0].byteOffset, a[0].byteLength) : new Uint8Array(a[0]);
    if (cut.at !== null && cut.due === null && String.fromCharCode(...b.subarray(0, 4)) === "NGJ4") {
      const record = b.slice();
      debugger;
      cut.due = reads.parsed(record).needs.at;
    } else if (cut.at === "written" && b.length === cut.due) {
      cut.at = null;
      const half = own.call(this, b.subarray(0, b.length >> 1), a[1]);
      debugger;
      return half + own.call(this, b.subarray(half), { at: (a[1]?.at ?? 0) + half });
    }
    return own.apply(this, a);
  });
  wrap(self.FileSystemFileHandle?.prototype, "move", async function (own, a) {
    const its = cut.due !== null && a.length > 1 && a[1] === "upp.nand";
    if (its && cut.at === "emptied") debugger;
    const moved = await own.apply(this, a);
    if (its && cut.at === "there") debugger;
    return moved;
  });
})()`;

/** Page `p`'s workers, each standing still where `CUT` has it: `arm(at)`; `still()`, true once one does; `go()`, on
 *  again from there. */
async function cuts(p, cdp) {
  const sessions = await inWorkers(p, CUT);
  let still = null;
  // told by the browser: a worker that stands still answers no question
  cdp.on((msg) => {
    if (msg.method === "Debugger.paused" && sessions.includes(msg.sessionId)) still = msg.sessionId;
  });
  for (const session of sessions) await cdp.send("Debugger.enable", {}, session);
  return {
    arm: async (at) => {
      for (const s of sessions) await p.evalIn(s, `void (__cut.at = ${JSON.stringify(at)})`);
    },
    still: () => still !== null || null,
    go: async () => {
      const session = still;
      still = null;
      await cdp.send("Debugger.resume", {}, session);
    },
  };
}

/** Fills the DiskOnChip's file of the phone in `folder`, which is closed (its journal gone), until the next block
 *  written makes the app write it whole: blocks that hold something, each as it is, put behind its end. The first
 *  addition behind the chip as made is what the file was last written whole with, and doesn't count: there is one
 *  before. The file's size then, and where it was filled from. */
const fill = (p, folder) =>
  p.eval(`(async () => {
    const reads = ${READS};
    let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    for (const x of ${JSON.stringify(folder)}.split("/")) d = await d.getDirectoryHandle(x);
    const up = d;
    const h = await (await d.getDirectoryHandle("media")).getFileHandle("upp.nand");
    const chip = reads.chip(new Uint8Array(await (await h.getFile()).arrayBuffer()));
    if (chip === null) throw new Error("no DiskOnChip's file");
    for await (const name of up.keys()) if (/^die\\.j[01]$/.test(name)) throw new Error("a closed phone's " + name);
    const held = [];
    for (let n = 0; n < chip.blocks; n++) if (chip.block(n) !== null) held.push([n, chip.block(n)]);
    const parts = [];
    let check = chip.check;
    const add = (blocks) => {
      const a = reads.more(blocks, check);
      parts.push(a.bytes);
      check = a.check;
    };
    if (chip.additions.length === 0) add(held.slice(0, 1));
    const counts = chip.additions.slice(1).reduce((n, a) => n + a.bytes, 0);
    const [one, two] = [1, 2].map((n) => reads.more(held.slice(0, n), check).bytes.length);
    const room = Math.floor((${ADDED_MAX} - counts - one) / (two - one)) + 1;
    if (room > held.length) throw new Error("the chip holds " + held.length + " blocks, " + room + " are wanted");
    if (room > 0) add(held.slice(0, room));
    const w = await h.createWritable({ keepExistingData: true });
    await w.truncate(chip.end);
    await w.seek(chip.end);
    for (const b of parts) await w.write(b);
    await w.close();
    return { from: chip.end, bytes: chip.end + parts.reduce((n, b) => n + b.length, 0) };
  })()`);

/** The whole files on their way into place, each one's name and size. */
const onTheWay = (p) =>
  p.eval(`(async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    const out = [];
    const writing = await root.getDirectoryHandle(".writing").catch(() => null);
    if (writing) for await (const [name, h] of writing.entries()) out.push({ name, size: (await h.getFile()).size });
    return out;
  })()`);

/** One state, whichever way the files have it: the die's, the chip's, the SIM card's and the clock's digests. */
const one = (kept) => JSON.stringify([kept.committed, kept.beside]);

export async function diskCut(h) {
  const { b, p: first, errors } = await h.page({ dsp: null, at: h.at });
  let p = first;
  const rounds = {};
  try {
    const made = await h.importDie(p);
    const run = await powerOn(p, 1);
    const folder = run.phone.folder.replace(/^this browser's /, "");
    const { name } = (await state(p)).phones.find((x) => x.key === made.key);
    const look = await openPage(b.cdp, new URL("appearance.js", h.at).href);
    const ran = async (ms) => {
      const to = ((await state(p))?.phone.guest_ms ?? 0) + ms;
      await untilMachine(p, (s) => (s?.phone.guest_ms >= to ? s : null), `${ms} ms more of the phone's time`);
    };
    const home = async () => {
      await ran(RUN_MS);
      await stop(p, "Stop now");
      await until(
        async () => ((await state(p))?.closing === false ? true : null),
        150_000,
        "the phone's files written",
      );
    };
    await home();
    for (const what of CUTS) {
      const r = (rounds[what] = {});
      const closed = await committedIn(look, folder);
      const fresh = await fill(look, folder);
      r.filled = await committedIn(look, folder);
      const cut = await cuts(p, b.cdp);
      await cut.arm(what);
      await powerOn(p, 1, name);
      await untilMachine(p, async () => cut.still(), "a record that needs the DiskOnChip's file", FIRST_WRITE);
      r.before = await committedIn(look, folder);
      await cut.go();
      await until(async () => cut.still(), 60_000, `the page still again (${what})`);
      const cutAt = Date.now();
      await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
      await until(
        () => look.eval(`navigator.locks.query().then((q) => q.held.length === 0 || null)`),
        30_000,
        "the closed page's locks gone",
      );
      r.parts = await onTheWay(look);
      r.left = await committedIn(look, folder);
      const wanted = r.left.waits?.bytes ?? 0;
      const whole = r.parts.find((x) => wanted > 0 && x.size === wanted);
      if (whole) r.next = await committedIn(look, folder, { file: `.writing/${whole.name}` });
      p = await openApp(b, h.at, errors);
      r.reopened_ms = Date.now() - cutAt;
      r.listed = await committedIn(look, folder);
      const again = await powerOn(p, 1, name);
      await home();
      r.after = await committedIn(look, folder);
      const middle = {
        written: r.parts.some((x) => x.size > 0 && x.size < wanted) && r.left.disk?.size === r.before.disk?.size,
        emptied: r.next !== undefined && r.left.disk === null,
        there: r.left.waits === null && r.left.newest > (r.before.newest ?? 0) && r.left.disk !== null,
      };
      const now = { written: r.before, emptied: r.next, there: r.left }[what];
      r.checks = {
        filled_alike: one(r.filled) === one(closed) && r.filled.disk.end === fresh.bytes,
        in_the_middle: middle[what],
        old_one_left: what !== "written" || one(r.left) === one(r.before),
        another_state: what === "written" || (now !== undefined && one(now) !== one(r.before)),
        // the new file's name is kept for another tab's this long (`STALE_MS`, the storage's)
        opened_soon: r.reopened_ms < 60_000,
        of_one_moment: now !== undefined && one(r.listed) === one(now),
        starts: again.phone.state === "running",
        closed_whole: r.after.files["die.j0"] === null && r.after.files["die.j1"] === null && !!r.after.disk,
      };
    }
    const checks = { no_errors: errors.length === 0 };
    for (const [what, r] of Object.entries(rounds))
      for (const [check, ok] of Object.entries(r.checks)) checks[`${what}_${check}`] = ok;
    return { ok: Object.values(checks).every(Boolean), checks, rounds, errors };
  } catch (e) {
    const s = await state(p).catch(() => null);
    throw new Error(`${e.message}; ${JSON.stringify({ phone: s?.phone, message: s?.message, rounds })}`, { cause: e });
  } finally {
    await b.close();
  }
}
