// SPDX-License-Identifier: MPL-2.0
// The copy a session keeps of the memory it started from, in the browser: the web core under Node on the OPFS stand-in
// (test/opfs.ts). Its replay log and the snapshots taken in it need that copy. It is written as it is, so a start does
// not wait for its packing, and packed once the phone has stopped. Prints one JSON line; exits 0 when it passed.
//
// `--case packed`: the copy is there as it is while the phone runs, *Storage…* counts it, and after the stop it is
// packed, the same bytes, the stop itself not held up. The phone started again in the middle of the packing starts, and
// nothing is packed while it runs; its stop has both copies packed. `--case cut`: the page gone in the middle of the
// packing, and once more after the packed copy took its place but before the plain one went. Each time the copy the
// browser kept reads as the memory the session's log names, the session's snapshot starts, and the open page packs it
// without a phone started; nothing of the cut is left. `--case little`: a browser whose quota has less than four times
// the copy left, and one that refuses the copy as too large for the room it said it had: the copy is packed as the
// phone starts, which starts and keeps its memory. `--case full`: a phone started from a snapshot, whose memory the
// browser refuses for as long as the copy lies there as it is, the record of it written by then: the copy is packed at
// once and the memory kept after all, the snapshot's. The same where the packed copy finds no room either before the
// plain one is gone.
//
//   node opfs-start-copies.ts --wasm DIR --image FILE --case packed|cut|little|full

import { createHash } from "node:crypto";
import { gunzipSync } from "node:zlib";

import type { NgfxeCore } from "../src/api.ts";
import type { PhoneOptions } from "../src/generated/protocol.ts";
import { finish, opt, ranAMoment, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const which = opt("--case") ?? "";
if (!wasm || !image || !["packed", "cut", "little", "full"].includes(which)) {
  console.error("usage: node opfs-start-copies.ts --wasm DIR --image FILE --case packed|cut|little|full");
  process.exit(2);
}

/** How long a step may take, on any computer, ms. */
const MOST_MS = 120_000;
const WRITING = "ngfxe/.writing/";
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const sha = (b: Uint8Array | undefined) => (b === undefined ? "none" : createHash("sha256").update(b).digest("hex"));
const checks: Record<string, boolean> = {};
const result: Record<string, unknown> = { case: which, ok: false };
const check = (name: string, ok: boolean, found?: unknown) => {
  checks[name] = ok;
  if (!ok) result[name] = found ?? null;
};
/** Whether `done` holds within the time a step may take. */
const until = async (done: () => boolean): Promise<boolean> => {
  for (const t0 = performance.now(); performance.now() - t0 < MOST_MS;) {
    if (done()) return true;
    await sleep(5);
  }
  return false;
};

/** The requests never answered, and the writes refused, once a case asks for them. */
let hold: (path: string, what: string) => boolean = () => false;
let refuse: (path: string, bytes?: Uint8Array) => boolean = () => false;
const storage = (files: ReadonlyMap<string, Uint8Array> = new Map(), quota?: number) =>
  installOpfs(files, {
    aged: true,
    ...(quota === undefined ? {} : { quota }),
    hold: (path, what) => hold(path, what),
    refuse: (path, bytes) => refuse(path, bytes),
  });
storage();
let core: NgfxeCore = await startNodeCore(wasm, { store: "opfs" });

try {
  await core.ready();
  const row = await runnableImage(core, image);
  const options: PhoneOptions = { ...row.options, sound: false, keep_state: true };
  const key = await core.makePhone(row.key, "Copied", options, "hle");
  const folder = `ngfxe/phones/${key.slice("phone:".length)}`;
  const memory = () => opfsFiles().get(`${folder}/media/upp.nor`);
  /** The copy of the `n`th session's start, as it is and packed. */
  const plain = (n: number, files = opfsFiles()) => files.get(`${folder}/replays/${String(n)}/start.nor`);
  const packed = (n: number, files = opfsFiles()) => files.get(`${folder}/replays/${String(n)}/start.nor.gz`);
  /** What a reader takes for it: the plain one, else the packed one unpacked. */
  const copy = (n: number, files = opfsFiles()) => {
    const gz = packed(n, files);
    return plain(n, files) ?? (gz === undefined ? undefined : new Uint8Array(gunzipSync(gz)));
  };
  /** The bytes of whole files on their way into place. */
  const onTheWay = () => [...opfsFiles()].filter(([f]) => f.startsWith(WRITING)).reduce((n, [, b]) => n + b.length, 0);
  const phones = async () => (await core.storage()).parts.find((p) => p.kind === "phones")?.bytes ?? 0;
  /** A stop, to the listing that ends it. */
  const stop = async () => {
    const listed = new Promise<void>((ok) => {
      const off = core.on("library", () => {
        off();
        ok();
      });
    });
    core.close();
    await listed;
  };
  /** The phone started from the snapshot `from`, to its first steps: its memory is kept by then, which it is not yet as
   *  its start is answered. */
  const stepsFrom = async (from: string) => {
    let first: number | null = null;
    const steps = new Promise<void>((ok) => {
      const off = core.on("status", (s) => {
        first ??= s.steps;
        if (s.steps <= first) return;
        off();
        ok();
      });
    });
    await core.open(key, options, { snapshot: from });
    await steps;
  };
  /** A snapshot of the running phone, once it is kept: its file. */
  const snapshot = async () => {
    const saved = new Promise<string>((ok) => {
      const off = core.on("snapshots", (e) => {
        const s = e.list.find((l) => l.name === "Moment");
        if (s) {
          off();
          ok(s.file);
        }
      });
    });
    core.command({ cmd: "save_snapshot", name: "Moment" });
    return saved;
  };
  /** The page gone and another opened over what the browser kept. */
  const again = async (files: ReadonlyMap<string, Uint8Array>, quota?: number) => {
    core.dispose();
    hold = () => false;
    storage(files, quota);
    core = await startNodeCore(wasm, { store: "opfs" });
    await core.ready();
  };

  // the first session starts from the library's image and copies nothing; the second from the phone's own memory
  await ranAMoment(core, key, options, false);
  const size = memory()?.length ?? 0;
  check("has_its_own_memory", size > 1 << 20, size);

  if (which === "packed") {
    const began = sha(memory());
    await ranAMoment(core, key, options, true);
    check("as_it_is_while_it_runs", sha(plain(2)) === began && packed(2) === undefined);
    const counted = await phones();
    check("counted", counted >= 2 * size, { counted, size });
    await stop();
    // the listing came before the packing
    check("the_stop_did_not_wait", plain(2) !== undefined && packed(2) === undefined);
    check("packed_after_the_stop", await until(() => packed(2) !== undefined && plain(2) === undefined));
    check("the_same_bytes", sha(copy(2)) === began);
    check("takes_less", (await phones()) < counted, counted);

    // started again in the middle of the packing
    await ranAMoment(core, key, options, true);
    const third = sha(plain(3));
    await stop();
    check("packing", await until(() => onTheWay() > 0));
    await core.open(key, options);
    const then = opfsFiles();
    check("gave_way", sha(plain(3, then)) === third && packed(3, then) === undefined);
    await sleep(2500);
    // (the phone's own small files are written meanwhile)
    check("not_while_a_phone_runs", plain(3) !== undefined && plain(4) !== undefined && onTheWay() < 1 << 20);
    await stop();
    check("both_packed", await until(() => [3, 4].every((n) => packed(n) !== undefined && plain(n) === undefined)));
    check("the_third_the_same", sha(copy(3)) === third);
    check("nothing_on_the_way", await until(() => onTheWay() === 0));
  } else if (which === "cut") {
    const began = sha(memory());
    await ranAMoment(core, key, options, true);
    const snap = await snapshot();
    const log = Buffer.from(opfsFiles().get(`${folder}/replays/2/session.ngrl`) ?? new Uint8Array(0));
    check("the_log_names_it", log.includes(Buffer.from(began, "hex")) || log.includes(began));

    // in the middle of the packing
    await stop();
    check("packing", await until(() => onTheWay() > 0));
    let at = opfsFiles();
    check("cut_in_the_middle", plain(2, at) !== undefined && packed(2, at) === undefined);
    check("reads_after_the_cut", sha(copy(2, at)) === began);
    await again(at);
    check("packed_by_the_open_page", await until(() => packed(2) !== undefined && plain(2) === undefined));
    check("the_same_bytes", sha(copy(2)) === began);

    // the packed copy in its place, the plain one not gone yet: the same page's storage, one step earlier
    at = new Map(at);
    await again(at);
    hold = (path, what) => what === "move" && path.startsWith(WRITING);
    check("both_there", (await until(() => packed(2) !== undefined)) && plain(2) !== undefined);
    at = opfsFiles();
    check("reads_after_that_cut", sha(copy(2, at)) === began);
    await again(at);
    // the session's snapshot starts from the copy as the cut left it
    await core.open(key, options, { snapshot: snap });
    check("its_snapshot_starts", core.state === "running", core.state);
    await stop();
    check("packed_at_last", await until(() => packed(2) !== undefined && plain(2) === undefined));
    check("still_the_same_bytes", sha(copy(2)) === began);
    check("nothing_on_the_way", await until(() => onTheWay() === 0));
    // ... and from the packed one
    await core.open(key, options, { snapshot: snap });
    await stop();
  } else if (which === "full") {
    const began = sha(memory());
    await ranAMoment(core, key, options, true);
    const snap = await snapshot();
    await stop();
    // what a start from the snapshot keeps where there is room
    await stepsFrom(snap);
    const wanted = sha(memory());
    await stop();
    check("all_packed", await until(() => [2, 3].every((n) => packed(n) !== undefined && plain(n) === undefined)));

    const said: string[] = [];
    core.on("notice", (n) => said.push(n.text));
    // from which size on a write is refused: the memory's, and then a packed copy's too
    for (const [n, from] of [
      [4, size],
      [5, 1 << 20],
    ] as const) {
      const refused: number[] = [];
      refuse = (path, bytes) =>
        (bytes?.length ?? 0) >= from &&
        path.startsWith(WRITING) &&
        plain(n) !== undefined &&
        refused.push(bytes?.length ?? 0) > 0;
      await stepsFrom(snap);
      check(`refused_${String(n)}`, refused.length === (n === 4 ? 1 : 2) && refused[0] === size, refused);
      // the copy is of the memory the snapshot's session started from
      check(`packed_for_it_${String(n)}`, plain(n) === undefined && sha(copy(n)) === began);
      check(`kept_${String(n)}`, sha(memory()) === wanted);
      await stop();
      refuse = () => false;
    }
    check("said_nothing", said.length === 0, said);
    // the next start goes on from there
    const left = sha(memory());
    await core.open(key, options);
    check("goes_on", core.state === "running" && sha(copy(6)) === left, core.state);
    await stop();
    check("nothing_on_the_way", await until(() => onTheWay() === 0));
  } else {
    // the browser says so
    let began = sha(memory());
    await again(opfsFiles(), 3 * size);
    await ranAMoment(core, key, options, true);
    check("packed_at_the_start", plain(2) === undefined && sha(copy(2)) === began);
    await stop();
    // it does not, and refuses the copy's write
    began = sha(memory());
    await again(opfsFiles());
    let refused = 0;
    refuse = (path, bytes) => bytes?.length === size && path.startsWith(WRITING) && ++refused > 0;
    await ranAMoment(core, key, options, true);
    check("refused", refused === 1, refused);
    check("packed_instead", plain(3) === undefined && sha(copy(3)) === began);
    check("runs", (core.status?.steps ?? 0) > 0);
    await stop();
    refuse = () => false;
    check("nothing_on_the_way", await until(() => onTheWay() === 0));
  }
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.checks = checks;
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
