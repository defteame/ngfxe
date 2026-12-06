// SPDX-License-Identifier: MPL-2.0
// *Export flash image* never hangs: the web core under Node on the OPFS stand-in (test/opfs.ts), a flash image taken
// in, then one stage of its export held back, as `--case` names it:
//
//   read     the image's file read: the storage never answering its lookup (`installOpfs`'s `hold`)
//   handoff  the file refused by the runtime (`Blob`), the hand-off to the page
//
// It passes when the export ends with a message naming the stage, shown once as an error notice and the request
// rejected with it, within the stage's bound and a margin; no file comes; and the core answers the next request (the
// library listed). Prints one JSON line; exits 0 when it passed.
//
//   node export-image-bounds.ts --wasm DIR --image FILE --case read|handoff

import type { Notice } from "../src/generated/protocol.ts";
import { finish, opt, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, type OpfsRequest } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const which = opt("--case") ?? "";

/** The name the page gives the file. */
const NAME = "Held image.nor";

/** A stage held back (module head): what the storage never answers (by the image's path from the storage's root),
 *  the message the export ends with, the stage's bound (no message sooner) and how long it may take. */
interface Case {
  hold: (path: string, what: OpfsRequest, file: string) => boolean;
  /** The runtime refuses the file (`handoff`). */
  noBlob?: boolean;
  words: RegExp;
  bound: number;
  ms: number;
}

const CASES: Record<string, Case> = {
  read: {
    hold: (path, what, file) => what === "file" && path === file,
    words: /^Export flash image: reading \S+ did not answer in 30 s: nothing exported$/,
    bound: 30_000,
    ms: 30_000 + 15_000,
  },
  handoff: {
    hold: () => false,
    noBlob: true,
    words: /^Export flash image: the browser would not make a file of Held image\.nor: nothing exported$/,
    bound: 0,
    ms: 15_000,
  },
};
const c = CASES[which];
if (!wasm || !image || !c) {
  console.error(`usage: node export-image-bounds.ts --wasm DIR --image FILE --case ${Object.keys(CASES).join("|")}`);
  process.exit(2);
}

/** The image's file whose requests are held, once it is in; none until the stage's turn comes. */
let held: string | null = null;
const tally = installOpfs(new Map(), { hold: (path, what) => held !== null && c.hold(path, what, held) });
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
const files: string[] = [];
core.on("notice", (n) => notices.push(n));
core.on("download", (d) => files.push(d.name));
const result: Record<string, unknown> = { case: which, ok: false };
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  const row = await runnableImage(core, image);
  result.key = row.key;
  // the stage held from now on
  const from = notices.length;
  const Blob0 = globalThis.Blob;
  let noBlobs = 0;
  if (c.noBlob) {
    globalThis.Blob = class extends Blob0 {
      constructor(parts?: BlobPart[], options?: BlobPropertyBag) {
        if (options?.type === "application/octet-stream") {
          noBlobs++;
          throw new TypeError("no Blob for a flash image here (the test's)");
        }
        super(parts, options);
      }
    };
  }
  held = `ngfxe/${row.key}`;
  const t0 = performance.now();
  const ended = await Promise.race([
    core.exportImage(row.key, NAME).then(
      (f) => ({ how: "file", text: f.name }),
      (e: unknown) => ({ how: "refused", text: e instanceof Error ? e.message : String(e) }),
    ),
    sleep(c.ms).then(() => ({ how: "none", text: `no answer in ${String(c.ms / 1000)} s` })),
  ]);
  const ms = Math.round(performance.now() - t0);
  held = null;
  globalThis.Blob = Blob0;
  // a second notice, a late file, given time to come
  await sleep(2000);
  // the next request answered (the library listed again): nothing left waiting behind the export
  const next = await Promise.race([core.refresh().then(() => true), sleep(15_000).then(() => false)]);
  const said = notices.slice(from).filter((n) => n.error);
  result.ended = { ...ended, ms };
  result.notices = notices.slice(from).map((n) => `${n.error ? "error" : "info"}: ${n.text}`);
  result.held = tally.held.slice(0, 5);
  result.blobs_refused = noBlobs;
  result.files = files;
  const checks = {
    held: c.noBlob ? noBlobs > 0 : tally.held.length > 0,
    refused_in_words: ended.how === "refused" && c.words.test(ended.text),
    in_its_time: ms >= c.bound && ms <= c.ms,
    said_once: said.length === 1 && c.words.test(said[0]?.text ?? ""),
    no_file: files.length === 0,
    next_answered: next,
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  finish(result, core);
}
