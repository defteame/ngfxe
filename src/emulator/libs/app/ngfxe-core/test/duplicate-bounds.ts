// SPDX-License-Identifier: MPL-2.0
// Duplicate never hangs: the web core under Node on the OPFS stand-in (test/opfs.ts), a phone made and run, then one
// stage of its duplicate held back — the storage never answering what that stage asks (`installOpfs`'s `hold`) — as
// `--case` names it:
//
//   keeper   the running phone's duplicate, a snapshot just saved: the snapshot's file never written (its move held),
//            the keeper's wait for what it was given before
//   listing  the stopped phone's duplicate: its folder's listing (its `media` folder's)
//   read     the stopped phone's duplicate: one of the files it takes read (its clock, `rtc.txt`)
//   write    the stopped phone's duplicate: one of the copy's files written (its clock's, the move into the copy's
//            folder)
//   none     the stopped phone's duplicate, nothing held: made as usual
//
// It passes when the duplicate ends with a message naming the stage, shown once as an error notice and the request
// rejected with it, within the stage's bound and a margin; no copy is left (no other phone listed, no folder of one in
// the storage); and the core answers the next request (the library listed). With nothing held, it passes when the copy
// is made and listed, its folder there, and no notice shown. Prints one JSON line; exits 0 when it passed.
//
//   node duplicate-bounds.ts --wasm DIR --image FILE --case keeper|listing|read|write|none

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles, type OpfsRequest } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const which = opt("--case") ?? "";

/** A stage held back: what the storage never answers (by the phone folder's path from the storage's root), the message
 *  the duplicate ends with, the stage's bound (no message sooner) and how long it may take. */
interface Case {
  /** Whether the phone runs as it is duplicated (else it is stopped). */
  running: boolean;
  hold: (path: string, what: OpfsRequest, folder: string) => boolean;
  words: RegExp;
  bound: number;
  ms: number;
}

const CASES: Record<string, Case> = {
  keeper: {
    running: true,
    hold: (path, what, folder) => what === "move" && path.startsWith(`${folder}/`) && path.endsWith(".snap"),
    words: /^The phone was not duplicated: keeping the phone's last changes did not answer in 5 s$/,
    bound: 5_000,
    ms: 5_000 + 15_000,
  },
  listing: {
    running: false,
    hold: (path, what, folder) => what === "list" && path === `${folder}/media`,
    words: /^The phone was not duplicated: listing the phone's files did not answer in 30 s$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  read: {
    running: false,
    hold: (path, what, folder) => what === "file" && path === `${folder}/rtc.txt`,
    words: /^The phone was not duplicated: reading rtc\.txt did not answer in 30 s$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  write: {
    running: false,
    // the copy's own clock, moved into its folder: any phone folder's but the duplicated one's
    hold: (path, what, folder) =>
      what === "move" &&
      path.startsWith("ngfxe/phones/") &&
      !path.startsWith(`${folder}/`) &&
      path.endsWith("/rtc.txt"),
    words: /^The phone was not duplicated: writing rtc\.txt did not answer in 30 s$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  none: {
    running: false,
    hold: () => false,
    words: /^$/,
    bound: 0,
    ms: 30_000,
  },
};
const c = CASES[which];
if (!wasm || !image || !c) {
  console.error(`usage: node duplicate-bounds.ts --wasm DIR --image FILE --case ${Object.keys(CASES).join("|")}`);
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
core.on("notice", (n) => notices.push(n));
const result: Record<string, unknown> = { case: which, ok: false };
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
/** The phone folders the storage holds now, by their paths from its root. */
const folders = () =>
  [
    ...new Set([...opfsFiles().keys()].map((p) => /^ngfxe\/phones\/[^/]+/.exec(p)?.[0]).filter((p) => p != null)),
  ].sort();
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  const { key, options, folder } = await madePhone(core, image, "Held phone");
  await ranAMoment(core, key, options, c.running);
  const before = folders();
  // the stage held from now on
  const from = notices.length;
  held = folder;
  if (c.running) {
    // the snapshot taken (its job given to the keeper, which then holds on its move; its file handed to the page at
    // once, while "Snapshot saved" waits for the write) before the duplicate is asked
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
    core.copyPhone(key, "Held copy").then(
      (k) => ({ how: "copied", text: k }),
      (e: unknown) => ({ how: "refused", text: e instanceof Error ? e.message : String(e) }),
    ),
    sleep(c.ms + BEFORE_MS).then(() => ({ how: "none", text: `no answer in ${String((c.ms + BEFORE_MS) / 1000)} s` })),
  ]);
  const ms = Math.round(performance.now() - t0);
  held = null;
  // a second notice, a late copy, given time to come
  await sleep(2000);
  // the next request answered (the library listed again): nothing left waiting behind the duplicate
  const listed = await Promise.race([core.refresh(), sleep(15_000 + BEFORE_MS).then(() => null)]);
  const said = notices.slice(from).filter((n) => n.error);
  const copies = listed?.phones.filter((p) => p.key !== key).map((p) => p.key) ?? null;
  result.ended = { ...ended, ms };
  result.notices = notices.slice(from).map((n) => `${n.error ? "error" : "info"}: ${n.text}`);
  result.held = tally.held.slice(0, 5);
  result.folders = { before, after: folders() };
  result.copies = copies;
  const checks =
    which === "none"
      ? {
          copied: ended.how === "copied" && copies !== null && copies.length === 1 && copies[0] === ended.text,
          its_folder: folders().length === before.length + 1,
          nothing_said: said.length === 0,
          next_answered: listed !== null,
        }
      : {
          held: tally.held.length > 0,
          refused_in_words: ended.how === "refused" && c.words.test(ended.text),
          in_its_time: ms >= c.bound && ms <= c.ms + BEFORE_MS,
          said_once: said.length === 1 && c.words.test(said[0]?.text ?? ""),
          no_copy: copies !== null && copies.length === 0 && folders().join() === before.join(),
          next_answered: listed !== null,
        };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  finish(result, core);
}
