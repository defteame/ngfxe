// SPDX-License-Identifier: MPL-2.0
// Export phone instance never hangs: the web core under Node on the OPFS stand-in (test/opfs.ts), a phone made and run,
// then one stage of its Export held back — the storage never answering what that stage asks (`installOpfs`'s `hold`) —
// as `--case` names it:
//
//   row      a row's Export (the phone stopped): its record looked up, the phone found in the storage
//   keeper   the running phone's Export, a snapshot just saved: the snapshot's file never written (its move held),
//            the keeper's wait for what it was given before
//   listing  a row's Export: the phone folder's listing (its `media` folder's: the row's lookup lists the folder too)
//   read     a row's Export: one of the folder's files read (its clock, which the row's lookup never reads)
//   handoff  a row's Export: the zip's file refused by the runtime (`Blob`), the hand-off to the page
//
// It passes when Export ends with a message naming the stage, shown once as an error notice and the export's promise
// rejected with it, within the stage's bound and a margin; no zip comes; and the core answers the next request (the
// library listed: nothing left waiting behind the export). Prints one JSON line; exits 0 when it passed.
//
//   node export-bounds.ts --wasm DIR --image FILE --case row|keeper|listing|read|handoff

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { installOpfs, type OpfsRequest } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const which = opt("--case") ?? "";

/** A stage held back: what the storage never answers (by the phone folder's path from the storage's root), the message
 *  Export ends with, the stage's bound (no message sooner) and how long it may take (the bound and a margin). */
interface Case {
  /** Whether the export is the running phone's (else the stopped phone's row's). */
  running: boolean;
  hold: (path: string, what: OpfsRequest, folder: string) => boolean;
  /** The runtime refuses the zip's file (`handoff`). */
  noBlob?: boolean;
  words: RegExp;
  bound: number;
  ms: number;
}

const CASES: Record<string, Case> = {
  row: {
    running: false,
    hold: (path, what, folder) => what === "file" && path === `${folder}/phone.toml`,
    words: /^Export: finding the phone in this browser's storage did not answer in 30 s: nothing exported$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  keeper: {
    running: true,
    hold: (path, what, folder) => what === "move" && path.startsWith(`${folder}/`) && path.endsWith(".snap"),
    words: /^Export: keeping the phone's last changes did not answer in 5 s: nothing exported$/,
    bound: 5_000,
    ms: 5_000 + 15_000,
  },
  listing: {
    running: false,
    hold: (path, what, folder) => what === "list" && path === `${folder}/media`,
    words: /^Export: listing the phone's files did not answer in 30 s: nothing exported$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  read: {
    running: false,
    hold: (path, what, folder) => what === "file" && path === `${folder}/rtc.txt`,
    words: /^Export: reading rtc\.txt did not answer in 30 s: nothing exported$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  handoff: {
    running: false,
    hold: () => false,
    noBlob: true,
    words: /^Export: the browser would not make a file of .+\.zip: nothing exported$/,
    bound: 0,
    ms: 15_000,
  },
};
const c = CASES[which];
if (!wasm || !image || !c) {
  console.error(`usage: node export-bounds.ts --wasm DIR --image FILE --case ${Object.keys(CASES).join("|")}`);
  process.exit(2);
}

/** How much longer it may take, ms: the page asks for a new phone's own files by itself, and where that request comes
 *  just before, the core gives it up first (its `FILE_MS`). */
const BEFORE_MS = 35_000;

/** The folder whose requests are held, once the phone is made; none until the stage's turn comes. */
let held: string | null = null;
const tally = installOpfs(new Map(), { hold: (path, what) => held !== null && c.hold(path, what, held) });
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
const zips: string[] = [];
core.on("notice", (n) => notices.push(n));
core.on("download", (d) => {
  if (d.name.endsWith(".zip")) zips.push(d.name);
});
const result: Record<string, unknown> = { case: which, ok: false };
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  const { key, options, folder } = await madePhone(core, image, "Held export");
  await ranAMoment(core, key, options, c.running);
  // the stage held from now on
  const from = notices.length;
  const Blob0 = globalThis.Blob;
  let noBlobs = 0;
  if (c.noBlob) {
    globalThis.Blob = class extends Blob0 {
      constructor(parts?: BlobPart[], options?: BlobPropertyBag) {
        if (options?.type === "application/zip") {
          noBlobs++;
          throw new TypeError("no Blob for a zip here (the test's)");
        }
        super(parts, options);
      }
    };
  }
  held = folder;
  if (c.running) {
    // the snapshot taken (its job given to the keeper, which then holds on its move; its file handed to the page at
    // once, while "Snapshot saved" waits for the write) before Export asks
    const taken = new Promise<void>((ok) => {
      const off = core.on("download", (d) => {
        if (d.name.endsWith(".snap")) {
          off();
          ok();
        }
      });
    });
    core.command({ cmd: "save_snapshot" });
    await Promise.race([taken, sleep(10_000)]);
  }
  const t0 = performance.now();
  const ended = await Promise.race([
    core.exportPhone(c.running ? "" : key).then(
      (z) => ({ how: "zip", text: z.name }),
      (e: unknown) => ({ how: "refused", text: e instanceof Error ? e.message : String(e) }),
    ),
    sleep(c.ms + BEFORE_MS).then(() => ({ how: "none", text: `no answer in ${(c.ms + BEFORE_MS) / 1000} s` })),
  ]);
  const ms = Math.round(performance.now() - t0);
  held = null;
  globalThis.Blob = Blob0;
  // a second notice, a late zip, given time to come
  await sleep(2000);
  // the next request answered (the library listed again): nothing left waiting behind the export
  const next = await Promise.race([core.refresh().then(() => true), sleep(15_000 + BEFORE_MS).then(() => false)]);
  const said = notices.slice(from).filter((n) => n.error && n.text.startsWith("Export"));
  result.ended = { ...ended, ms };
  result.notices = notices.slice(from).map((n) => `${n.error ? "error" : "info"}: ${n.text}`);
  result.held = tally.held.slice(0, 5);
  result.blobs_refused = noBlobs;
  result.zips = zips;
  const checks = {
    held: c.noBlob ? noBlobs > 0 : tally.held.length > 0,
    refused_in_words: ended.how === "refused" && c.words.test(ended.text),
    in_its_time: ms >= c.bound && ms <= c.ms + BEFORE_MS,
    said_once: said.length === 1 && c.words.test(said[0]?.text ?? ""),
    no_zip: zips.length === 0,
    next_answered: next,
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  finish(result, core);
}
