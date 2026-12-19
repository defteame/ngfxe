// SPDX-License-Identifier: MPL-2.0
// *Export flash image* never hangs, and hands over every file or none: the web core under Node on the OPFS stand-in
// (test/opfs.ts), a flash image taken in, then one stage of its export held back, as `--case` names it:
//
//   read     a file's read: the storage never answering its lookup (`installOpfs`'s `hold`); the image's, or with
//            `--nand` the NAND's beside it, read after the image's
//   handoff  the file refused by the runtime (`Blob`), the hand-off to the page
//   both     (`--nand`) nothing held: the image and its NAND, each a download of its own with its bytes as kept, the
//            NAND named as the image with its own extension, the answer the image's
//
// A held case passes when the export ends with a message naming the stage (the file held), shown once as an error
// notice and the request rejected with it, within the stage's bound and a margin; no file comes, not even the image's
// where its NAND is held; and the core answers the next request (the library listed). With `--nand FILE` (the 6230's
// NAND beside its image) the TIKU family's module is the core, and the two files are taken in together, as a person
// picks both. Prints one JSON line; exits 0 when it passed.
//
//   node export-image-bounds.ts --wasm DIR --image FILE [--nand FILE] --case read|handoff|both

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { basename } from "node:path";

import type { Notice } from "../src/generated/protocol.ts";
import { finish, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, type OpfsRequest } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const nand = opt("--nand");
const which = opt("--case") ?? "";

/** The name the page gives the file, and the one its NAND goes out under. */
const NAME = "Held image.nor";
const NAND_NAME = "Held image.nand";

/** A stage held back (module head): what the storage never answers (by the file's path from the storage's root), the
 *  message the export ends with, the stage's bound (no message sooner) and how long it may take; `both`, nothing held,
 *  the two files expected. */
interface Case {
  hold: (path: string, what: OpfsRequest, file: string) => boolean;
  /** The runtime refuses the file (`handoff`). */
  noBlob?: boolean;
  /** Nothing held: both files come (`both`, with `--nand`). */
  both?: boolean;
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
  both: {
    hold: () => false,
    both: true,
    words: /^$/,
    bound: 0,
    ms: 15_000,
  },
};
const c = CASES[which];
if (!wasm || !image || !c || (c.both === true && !nand)) {
  console.error(
    `usage: node export-image-bounds.ts --wasm DIR --image FILE [--nand FILE] --case ${Object.keys(CASES).join("|")} ` +
      "(both needs --nand)",
  );
  process.exit(2);
}

/** A file's SHA-256. */
const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");

/** The file whose requests are held, once it is in; none until the stage's turn comes. */
let held: string | null = null;
const tally = installOpfs(new Map(), { hold: (path, what) => held !== null && c.hold(path, what, held) });
const core = await startNodeCore(wasm, nand ? { store: "opfs", family: "tiku" } : { store: "opfs" });
const notices: Notice[] = [];
const files: { name: string; sha256: string; size: number }[] = [];
const reads: Promise<void>[] = [];
core.on("notice", (n) => notices.push(n));
core.on("download", (d) => {
  reads.push(
    d.blob.arrayBuffer().then((b) => {
      const bytes = new Uint8Array(b);
      files.push({ name: d.name, sha256: sha(bytes), size: bytes.length });
    }),
  );
});
const result: Record<string, unknown> = { case: which, nand: nand !== undefined, ok: false };
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  // the image taken in, with its NAND picked beside it where there is one
  const picked = [image, ...(nand ? [nand] : [])].map((f) => ({
    file: new File([new Uint8Array(readFileSync(f))], basename(f)),
    path: basename(f),
  }));
  const { report } = await core.import(picked);
  const model = await core.library();
  const row = model.images.find((i) => i.why == null);
  if (!row) throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
  result.key = row.key;
  result.media = row.media ?? null;
  if (nand && report.media !== 1) throw new Error(`its NAND not taken in beside it: ${JSON.stringify(report)}`);
  // the file held from now on: the NAND's where there is one (read after the image's), else the image's
  const nandKey = row.key.replace(/\.[^./]*$/, ".nand");
  const heldKey = nand ? nandKey : row.key;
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
  held = `ngfxe/${heldKey}`;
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
  await Promise.all(reads);
  // the next request answered (the library listed again): nothing left waiting behind the export
  const next = await Promise.race([core.refresh().then(() => true), sleep(15_000).then(() => false)]);
  const said = notices.slice(from).filter((n) => n.error);
  result.ended = { ...ended, ms };
  result.notices = notices.slice(from).map((n) => `${n.error ? "error" : "info"}: ${n.text}`);
  result.held = tally.held.slice(0, 5);
  result.blobs_refused = noBlobs;
  result.files = files;
  const checks: Record<string, boolean> = c.both
    ? {
        held: true,
        // the answer the image's own file, then its NAND beside it, each as kept
        answered_with_the_image: ended.how === "file" && ended.text === NAME,
        both_files: JSON.stringify(files.map((f) => f.name)) === JSON.stringify([NAME, NAND_NAME]),
        the_image_as_kept: files[0]?.sha256 === sha(readFileSync(image)),
        the_nand_as_kept: files[1]?.sha256 === sha(readFileSync(nand ?? "")),
        nothing_said: said.length === 0,
        next_answered: next,
      }
    : {
        held: c.noBlob ? noBlobs > 0 : tally.held.length > 0,
        refused_in_words: ended.how === "refused" && c.words.test(ended.text),
        // a read held is said by the file it is
        names_the_file: c.noBlob === true || ended.text.includes(`reading ${heldKey} `),
        in_its_time: ms >= c.bound && ms <= c.ms,
        said_once: said.length === 1 && c.words.test(said[0]?.text ?? ""),
        // none at all: never the image without its NAND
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
