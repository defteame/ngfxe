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
import { inflateRawSync } from "node:zlib";

import { openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { phoneMenu, powerOn, state, stop, zipNames } from "./drive.mjs";

/** A phone folder's kept state, read from the origin's storage directly (`navigator.storage`, no handle asked; files a
 *  worker holds open are read as they stand): the die's size and SHA-256, the journal's files and the sequence numbers
 *  of their whole records, the newest one, and the SHA-256 of the state they commit (the die with the newest whole
 *  record laid over it, in `ngfxe_app_shell::journal`'s format). */
export function committedIn(p, folder) {
  return p.eval(`(async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    const file = async (path) => {
      let d = root;
      const parts = path.split("/");
      try {
        for (const x of parts.slice(0, -1)) d = await d.getDirectoryHandle(x);
        return new Uint8Array(await (await (await d.getFileHandle(parts.at(-1))).getFile()).arrayBuffer());
      } catch (e) {
        if (e.name === "NotFoundError") return null;
        throw e;
      }
    };
    const hex = async (b) =>
      [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join("");
    const folder = ${JSON.stringify(folder)};
    const die = await file(folder + "/media/upp.nor");
    const files = {};
    const records = [];
    for (const name of ["die.j0", "die.j1"]) {
      const b = await file(folder + "/" + name);
      files[name] = b === null ? null : b.length;
      if (b === null || die === null || b.length < 60 || String.fromCharCode(...b.subarray(0, 4)) !== "NGJ1") continue;
      const body = b.length - 32;
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", b.subarray(0, body)));
      if (!digest.every((x, i) => x === b[body + i])) continue;
      const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
      const seq = Number(v.getBigUint64(4, true));
      const len = Number(v.getBigUint64(12, true));
      const block = v.getUint32(20, true);
      const count = v.getUint32(24, true);
      if (len !== die.length || block === 0) continue;
      let at = 28 + 4 * count;
      const blocks = [];
      for (let k = 0; k < count; k++) {
        const start = v.getUint32(28 + 4 * k, true) * block;
        const n = Math.min(start + block, len) - start;
        blocks.push([start, at, n]);
        at += n;
      }
      if (at === body) records.push({ seq, b, blocks });
    }
    records.sort((x, y) => y.seq - x.seq);
    const newest = records[0] ?? null;
    let committed = die;
    if (die !== null && newest !== null) {
      committed = die.slice();
      for (const [start, at, n] of newest.blocks) committed.set(newest.b.subarray(at, at + n), start);
    }
    return {
      die: die === null ? null : { size: die.length, sha256: await hex(die) },
      files,
      records: records.map((r) => r.seq),
      newest: newest?.seq ?? null,
      committed: committed === null ? null : await hex(committed),
    };
  })()`);
}

/** A zip's entry whose name ends with `suffix`, its bytes (stored or deflated). */
export function zipEntry(zip, suffix) {
  let eocd = -1;
  for (let i = zip.length - 22; i >= Math.max(0, zip.length - 65557); i--) {
    if (zip.readUInt32LE(i) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) return null;
  const count = zip.readUInt16LE(eocd + 10);
  let at = zip.readUInt32LE(eocd + 16);
  for (let k = 0; k < count && zip.readUInt32LE(at) === 0x02014b50; k++) {
    const method = zip.readUInt16LE(at + 10);
    const size = zip.readUInt32LE(at + 20);
    const [n, x, c] = [zip.readUInt16LE(at + 28), zip.readUInt16LE(at + 30), zip.readUInt16LE(at + 32)];
    const local = zip.readUInt32LE(at + 42);
    const name = zip.toString("utf8", at + 46, at + 46 + n);
    if (name.endsWith(suffix)) {
      const from = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
      const data = zip.subarray(from, from + size);
      return method === 8 ? inflateRawSync(data) : Buffer.from(data);
    }
    at += 46 + n + x + c;
  }
  return null;
}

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
    await phoneMenu(p, card.name, "Export phone instance");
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
      export_holds_it: zipDie !== null && sha256(zipDie) === after.committed,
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
