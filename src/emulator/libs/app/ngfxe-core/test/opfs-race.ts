// SPDX-License-Identifier: MPL-2.0
// The web core's storage under stress: the core under Node on the OPFS stand-in (test/opfs.ts: Chrome's rule, one open
// access handle per file), a phone run at full speed from power-on — its boot writes the session's logs slice after
// slice — and meanwhile, round after round: a snapshot saved, the library refreshed (every row identified, the running
// phone's flash image among them), Export phone instance. It passes when the stand-in refused no access handle (the
// core never asked for a second handle on a file), no file failed to be written or read, every zip holds the session's
// replay log and its flash image, never the lines it printed, and every snapshot's download came. It also times each
// snapshot: the command to its notice (the machine's turn) and to its download. Run under `--expose-gc`, it collects
// garbage every 10 ms, so a request whose file handle the core let go too soon is lost (the stand-in's rule) and the
// export waiting on it never ends: each is given 60 s. Prints one JSON line; exits 0 when it passed.
//
//   node --expose-gc opfs-race.ts --wasm DIR --image FILE [--rounds N]

import { readFileSync } from "node:fs";
import { basename } from "node:path";

import { opt, startNodeCore } from "./node-core.ts";
import { installOpfs } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const rounds = Number(opt("--rounds") ?? "12");
if (!wasm || !image) {
  console.error("usage: node opfs-race.ts --wasm DIR --image FILE [--rounds N]");
  process.exit(2);
}

/** The names of a zip's entries, from its central directory. */
function zipNames(z: Uint8Array): string[] {
  const v = new DataView(z.buffer, z.byteOffset, z.byteLength);
  let end = -1;
  for (let i = z.length - 22; i >= Math.max(0, z.length - 22 - 65535); i--) {
    if (v.getUint32(i, true) === 0x06054b50) {
      end = i;
      break;
    }
  }
  if (end < 0) {
    throw new Error("not a zip: no end of central directory");
  }
  const count = v.getUint16(end + 10, true);
  let at = v.getUint32(end + 16, true);
  const names: string[] = [];
  for (let k = 0; k < count; k++) {
    if (v.getUint32(at, true) !== 0x02014b50) {
      throw new Error(`not a zip: entry ${k} of its central directory`);
    }
    const n = v.getUint16(at + 28, true);
    const extra = v.getUint16(at + 30, true);
    const comment = v.getUint16(at + 32, true);
    names.push(new TextDecoder().decode(z.subarray(at + 46, at + 46 + n)));
    at += 46 + n + extra + comment;
  }
  return names;
}

const tally = installOpfs();
// often collected: a file handle let go before its request's answer is gone before it comes (test/opfs.ts)
const gc = (globalThis as { gc?: () => void }).gc;
if (gc) {
  setInterval(gc, 10).unref();
}
const core = await startNodeCore(wasm, { store: "opfs" });
const result: Record<string, unknown> = { ok: false };
const errors: string[] = [];
core.on("notice", (n) => {
  if (n.error) {
    errors.push(n.text);
  }
});
core.on("error", (e) => errors.push(e.message));
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  const bytes = new Uint8Array(readFileSync(image));
  await core.import([new File([bytes], basename(image))]);
  const model = await core.library();
  const row = model.images.find((i) => i.why == null);
  if (!row) {
    throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
  }
  const options = model.options.find(([k]) => k === row.key)?.[1] ?? model.defaults;
  await core.open(row.key, { ...options, sound: false, keep_state: true });
  core.command({ cmd: "full_speed", on: true });
  const zips: { entries: number; replay: boolean; log: boolean; die: boolean; ms: number }[] = [];
  const snaps: { taken_ms: number | null; download_ms: number | null }[] = [];
  let steps = 0;
  core.on("status", (s) => {
    steps = s.steps;
  });
  for (let i = 0; i < rounds; i++) {
    // a snapshot, timed: the command to its notice (said once the keeper wrote it) and to its download (at once)
    const t0 = performance.now();
    const snap: { taken_ms: number | null; download_ms: number | null } = { taken_ms: null, download_ms: null };
    const offs = [
      core.on("notice", (n) => {
        if (snap.taken_ms === null && n.text.startsWith("Snapshot saved")) {
          snap.taken_ms = Math.round(performance.now() - t0);
        }
      }),
      core.on("download", (d) => {
        if (snap.download_ms === null && d.name.endsWith(".snap")) {
          snap.download_ms = Math.round(performance.now() - t0);
        }
      }),
    ];
    core.command({ cmd: "save_snapshot" });
    // the library, every row identified (the running phone's flash image among them), while the logs are written
    const refreshed = core.refresh();
    // Export phone instance while the logs are written
    const t1 = performance.now();
    const z = await Promise.race([
      core.exportPhone(""),
      new Promise<never>((_, fail) =>
        setTimeout(() => fail(new Error(`export ${i} did not end in 60 s`)), 60_000).unref(),
      ),
    ]);
    if (z.type !== "download") throw new Error("the web's export is a download");
    const names = zipNames(new Uint8Array(await z.blob.arrayBuffer()));
    zips.push({
      entries: names.length,
      replay: names.some((n) => n.endsWith("/session.ngrl")),
      log: names.some((n) => n.endsWith("/session.log")),
      die: names.some((n) => n.endsWith("/media/upp.nor")),
      ms: Math.round(performance.now() - t1),
    });
    await refreshed;
    // the snapshot's download, if it has not come yet (30 s at most)
    for (let k = 0; k < 300 && snap.download_ms === null; k++) {
      await new Promise((ok) => setTimeout(ok, 100));
    }
    offs.forEach((off) => off());
    snaps.push(snap);
  }
  result.steps = steps;
  result.zips = zips;
  result.snapshots = snaps;
  const closed = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state === "closed") {
        off();
        ok();
      }
    });
  });
  core.close();
  await closed;
  result.ok =
    tally.refused.length === 0 &&
    tally.lost.length === 0 &&
    errors.length === 0 &&
    zips.every((z) => z.replay && !z.log && z.die) &&
    snaps.every((s) => s.download_ms !== null);
} catch (e) {
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  result.opened = tally.opened;
  result.refused = tally.refused.length;
  result.refusals = tally.refused.slice(0, 5);
  result.remove_refused = tally.removeRefused;
  result.lost = tally.lost.slice(0, 5);
  result.gc = gc !== undefined;
  result.errors = errors.slice(0, 10);
  process.stdout.write(`${JSON.stringify(result)}\n`);
  core.dispose();
  // disposed, the core holds nothing open: the process ends by itself (should anything keep it, report it and fail)
  setTimeout(() => {
    console.error("opfs-race: something held the process open after dispose()");
    process.exit(3);
  }, 10_000).unref();
  process.exitCode = result.ok === true ? 0 : 1;
}
