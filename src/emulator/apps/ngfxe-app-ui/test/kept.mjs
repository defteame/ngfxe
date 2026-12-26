// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `kept-cut` scene: a running phone's page closed as a tab is (no stop, mid-run, between two commits of its
// kept state), then the app opened again in the same browser. The folder holds the state last committed before the
// close (the kept die's journal, `ngfxe_app_shell::journal`, which the listing writes into the die), never an older one
// or a mix; *Export phone instance* from Home holds that state, never the journal; the phone powers on from it; a clean
// close leaves no journal. The page, the die's phone and the downloads are the harness's (`h`: e2e.mjs's `page`,
// `importDie`, `downloads` and the page's address `at`).
import { createHash } from "node:crypto";
import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";

import { openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { exportCard, powerOn, state, stop, zipNames } from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

/** A phone folder's kept state, read from the origin's storage directly (`navigator.storage`, no handle asked; files a
 *  worker holds open are read as they stand): the die's size and SHA-256, the journal's files and the sequence numbers
 *  of their whole records, the newest one, and the SHA-256 of the state they commit (the die with the newest whole
 *  record laid over it, in `ngfxe_app_shell::journal`'s format), with that of the SIM card and of the clock kept with it:
 *  the newest record's where it has them, else the folder's own files'. A phone with a NAND beside its die has both in
 *  one record, the die's bytes first: the NAND's state is told with the card's. A whole record that is not for exactly
 *  that memory, or is of a kind not known here, is an error, never passed over. A file written to as it is read is
 *  refused (`NotReadableError`): read again, for up to 5 s. */
export function committedIn(p, folder) {
  return p.eval(`(async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    const file = async (path) => {
      const parts = path.split("/");
      for (const from = performance.now(); ; ) {
        try {
          let d = root;
          for (const x of parts.slice(0, -1)) d = await d.getDirectoryHandle(x);
          return new Uint8Array(await (await (await d.getFileHandle(parts.at(-1))).getFile()).arrayBuffer());
        } catch (e) {
          if (e.name === "NotFoundError") return null;
          if (e.name !== "NotReadableError" || performance.now() - from > 5000) throw e;
          await new Promise((ok) => setTimeout(ok, 50));
        }
      }
    };
    const hex = async (b) =>
      [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join("");
    const folder = ${JSON.stringify(folder)};
    const die = await file(folder + "/media/upp.nor");
    const nand = await file(folder + "/media/upp.nand");
    const memory = die === null || nand === null ? die : new Uint8Array(await new Blob([die, nand]).arrayBuffer());
    const files = {};
    const records = [];
    for (const name of ["die.j0", "die.j1"]) {
      const b = await file(folder + "/" + name);
      files[name] = b === null ? null : b.length;
      if (b === null || die === null || b.length < 96) continue;
      const body = b.length - 32;
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", b.subarray(0, body)));
      if (!digest.every((x, i) => x === b[body + i])) continue;
      const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
      const seq = Number(v.getBigUint64(4, true));
      const len = Number(v.getBigUint64(12, true));
      const block = v.getUint32(20, true);
      const count = v.getUint32(24, true);
      const kind = String.fromCharCode(...b.subarray(0, 4));
      if ((kind !== "NGJ2" && kind !== "NGJ3") || len !== memory.length || block === 0)
        throw new Error(name + ": a record " + kind + " for " + len + " bytes, the memory has " + memory.length);
      // a record for one die alone names its digest
      const only = [...b.subarray(32, 64)].map((x) => x.toString(16).padStart(2, "0")).join("");
      if (!/^0+$/.test(only) && only !== (await hex(memory))) continue;
      let at = 64 + 4 * count;
      const blocks = [];
      for (let k = 0; k < count; k++) {
        const start = v.getUint32(64 + 4 * k, true) * block;
        const n = Math.min(start + block, len) - start;
        blocks.push([start, at, n]);
        at += n;
      }
      const kept = {};
      for (let k = 0; k < v.getUint32(28, true); k++) {
        const from = at + 8 + v.getUint32(at, true);
        const to = from + v.getUint32(at + 4, true);
        kept[new TextDecoder().decode(b.subarray(at + 8, from))] = b.subarray(from, to);
        at = to;
      }
      // what a memory card's file got new
      if (kind === "NGJ3") {
        const added = v.getUint32(at, true);
        at += 4;
        for (let k = 0; k < added; k++) at += 24 + v.getUint32(at, true) + v.getUint32(at + 4, true);
      }
      if (at !== body) throw new Error(name + ": a record of " + b.length + " bytes that ends at " + at);
      records.push({ seq, b, blocks, kept });
    }
    records.sort((x, y) => y.seq - x.seq);
    const newest = records[0] ?? null;
    let committed = die;
    let committedNand = nand;
    if (die !== null && newest !== null) {
      const laid = memory.slice();
      for (const [start, at, n] of newest.blocks) laid.set(newest.b.subarray(at, at + n), start);
      committed = laid.subarray(0, die.length);
      if (nand !== null) committedNand = laid.subarray(die.length);
    }
    const beside = committedNand === null ? {} : { "media/upp.nand": await hex(committedNand) };
    for (const name of ["media/upp.sim", "rtc.txt"]) {
      const f = newest?.kept[name] ?? (await file(folder + "/" + name));
      beside[name] = f === null ? null : await hex(f);
    }
    return {
      beside,
      die: die === null ? null : { size: die.length, sha256: await hex(die) },
      files,
      records: records.map((r) => r.seq),
      newest: newest?.seq ?? null,
      committed: committed === null ? null : await hex(committed),
    };
  })()`);
}

/** The bytes of a zip's entry whose name ends with `suffix`; null where there is none. */
export const zipEntry = (zip, suffix) => zipEntries(zip).find((e) => e.name.endsWith(suffix))?.data ?? null;

const sha256 = (b) => createHash("sha256").update(b).digest("hex");

export async function keptCut(h) {
  // each phase's end, seconds from the scene's start: where a slow run spent its time
  const t0 = Date.now();
  const phases = {};
  const mark = (name) => {
    phases[name] = Number(((Date.now() - t0) / 1000).toFixed(1));
  };
  const { b, p: first, errors } = await h.page();
  mark("page");
  const dl = await h.downloads(b);
  let p = first;
  try {
    const made = await h.importDie(p);
    mark("die_taken_in");
    const run = await powerOn(p, 1);
    mark("running");
    const folder = run.phone.folder.replace(/^this browser's /, "");
    // a commit while the phone runs, its state read at once, then the page closed: mid-run, the next commit a period
    // away
    const n0 = (await state(p)).core.stats?.persists ?? 0;
    const committedRun = await until(
      async () => {
        const s = await state(p);
        return s?.phone.state === "running" && (s.core.stats?.persists ?? 0) > n0 ? s : null;
      },
      60000,
      "a periodic commit of the running phone's state",
    );
    mark("commit_seen");
    const before = await committedIn(p, folder);
    await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
    mark("closed");
    // the closed tab must not come back restored and running the same phone: the profile's sessions are removed where
    // the running browser allows (Windows keeps its open files), and the app's pages are counted below
    try {
      rmSync(join(b.profile, "Default", "Sessions"), { recursive: true, force: true });
    } catch {
      // held by the browser; no restart follows, so nothing restores them
    }
    // the app opened again in the same browser: the origin's storage as the close left it
    const log = (l) => {
      if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
    };
    p = await openPage(b.cdp, h.at, log, { windowErrors: true });
    mark("reopened");
    const home = await until(
      async () => {
        const s = await state(p);
        return s && s.phase === "ready" && !s.model.scanning ? s : null;
      },
      120000,
      "Home in the page opened again",
    );
    mark("listed");
    const after = await committedIn(p, folder);
    const { targetInfos } = await b.cdp.send("Target.getTargets");
    const pages = targetInfos.filter((t) => t.type === "page" && t.url.startsWith(new URL(h.at).origin)).length;
    // *Export phone instance* from Home: the zip's die is the committed state, with no journal
    const card = home.phones.find((x) => x.key === made.key);
    await exportCard(p, card.name);
    const zip = readFileSync(await dl.wait(".zip"));
    mark("exported");
    const names = (zipNames(zip) ?? []).map((e) => e.name);
    const zipDie = zipEntry(zip, "media/upp.nor");
    // powered on from it, run, then stopped as a person does: the journal let go
    const again = await powerOn(p, 1, card.name);
    mark("powered_on_again");
    await stop(p);
    await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
    mark("stopped");
    const closed = await committedIn(p, folder);
    const checks = {
      // the state read before the close: the newest record committed, over the die
      committed_before: before.newest !== null && before.committed !== null,
      // the reopened folder holds that state (its journal written into the die by the listing, or by the power-on):
      // never older, never a mix
      never_older: after.committed === before.committed,
      // its card and its clock with it, of the same moment
      card_and_clock: JSON.stringify(after.beside) === JSON.stringify(before.beside) && !!before.beside["rtc.txt"],
      export_holds_it: zipDie !== null && sha256(zipDie) === after.committed,
      export_holds_those: Object.entries(after.beside).every(([f, sum]) => {
        const there = zipEntry(zip, f);
        return (there === null ? null : sha256(there)) === sum;
      }),
      export_has_no_journal: names.length > 0 && !names.some((n) => /die\.j[01]$/.test(n)),
      one_page: pages === 1,
      powered_on: again.phone.state === "running",
      closed_without_journal: closed.files["die.j0"] === null && closed.files["die.j1"] === null,
      no_errors: errors.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      phases,
      persists_before: committedRun.core.stats?.persists,
      before,
      after,
      closed,
      zip: names,
      errors,
    };
  } finally {
    dl.remove();
    await b.close();
  }
}
