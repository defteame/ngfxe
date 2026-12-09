// SPDX-License-Identifier: MPL-2.0
// A phone's options the storage refuses to keep are reported, naming the phone, and its options file is never left
// empty for good: the web core under Node on the OPFS stand-in (test/opfs.ts), a phone made from the image, then its
// storage refusing steps of the whole-file write of its `options.toml` (as a browser whose storage is full refuses,
// `QuotaExceededError`) while its Configure sheet's Save asks the core to keep new options (`remember`) and to list the
// library again. Prints one JSON line; exits 0 when it passed.
//
// `--at` names what is refused:
// - `move` (the default): the move of the whole-file write over `options.toml`, its last step. The core writes the
//   new options in place instead: the Save is kept, the file holds them, and nothing is said.
// - `write`: the write into its temporary before (what Chrome does with a full storage), told by its bytes (the
//   options' text). The core sends an error naming the phone (`options_not_kept`, its key), in plain words, before the
//   listing, so the page ends that phone's Save as not kept; the file is as it was.
// - `full`: the move, and the new options written in place (no room for them), yet not the old options' bytes, which
//   had their room. Said as with `write`; the old options go back: the file is as it was, and no temporary is left.
// - `all`: every write at `options.toml`, the old bytes back included. Said as with `write`, and that the options before
//   are lost; the file is left empty, and the next start (a session later, refusing nothing) puts the new options in its
//   place.
//
//   node opfs-options.ts --wasm DIR --image FILE [--at move|write|full|all]

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const at = opt("--at") ?? "move";
if (!wasm || !image || !["move", "write", "full", "all"].includes(at)) {
  console.error("usage: node opfs-options.ts --wasm DIR --image FILE [--at move|write|full|all]");
  process.exit(2);
}

/** The options' own text as the core writes it (`PhoneOptions::to_toml`'s first line): a temporary's bytes that are the
 *  options' file's. */
const OPTIONS_HEAD = new TextEncoder().encode("# ngfxe: the options this phone runs with");
const isOptions = (b: Uint8Array) => OPTIONS_HEAD.every((x, i) => b[i] === x);
const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);
const text = (b: Uint8Array | undefined) => new TextDecoder().decode(b ?? new Uint8Array(0));
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const temporaries = (files: Map<string, Uint8Array>) =>
  [...files.keys()].filter((p) => p.startsWith("ngfxe/.writing/"));

let refusing = false;
/** The options' file as the phone was made: the bytes `full` lets back. */
let old: Uint8Array = new Uint8Array(0);
const tally = installOpfs(new Map(), {
  refuse: (path, bytes) => {
    if (!refusing) return false;
    const here = path.endsWith("/options.toml");
    if (at === "move") return here && bytes === undefined;
    if (at === "write") return bytes !== undefined && isOptions(bytes);
    if (at === "full") return here && (bytes === undefined || !same(bytes, old));
    return here;
  },
});
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
core.on("notice", (n) => notices.push(n));
const ready = await core.ready();
const { key, options, folder } = await madePhone(core, image, "Refused options");
const file = `${folder}/options.toml`;
old = opfsFiles().get(file) ?? new Uint8Array(0);
const before = text(old);
const scale = options.scale === 3 ? 4 : 3;
const isNew = (t: string) => t.includes(`scale = ${String(scale)}`);

// the storage full from now on for the phone's options: a Save of new ones, and the listing it asks for next
refusing = true;
const from = notices.length;
const named = () =>
  notices
    .slice(from)
    .filter((n) => n.error && n.options_not_kept === key && n.text.startsWith("this browser's storage"));
const naming = () => notices.slice(from).filter((n) => n.error);
core.remember(key, { ...options, scale });
const listed = core.refresh();
await Promise.race([listed, sleep(30000)]);
if (at === "move") {
  // kept in place: the new options in the file (10 s at most), then a moment for a notice that is not due
  for (let i = 0; i < 100 && !isNew(text(opfsFiles().get(file))); i++) await sleep(100);
  await sleep(500);
} else {
  // the notice (10 s at most: a silent core never sends it)
  for (let i = 0; i < 100 && named().length === 0; i++) await sleep(100);
}
const said = notices.slice(from);
const atEnd = opfsFiles();
const after = text(atEnd.get(file));
const left = temporaries(atEnd);

// `all`: the next start, over what the browser kept a session later, refusing nothing
let next = "";
let leftNext: string[] = [];
let last = core;
if (at === "all") {
  core.dispose();
  installOpfs(atEnd, { aged: true });
  last = await startNodeCore(wasm, { store: "opfs" });
  await last.ready();
  next = text(opfsFiles().get(file));
  leftNext = temporaries(opfsFiles());
}

const refusedHere = tally.writesRefused.some((p) => p === file);
const checks: Record<string, boolean> =
  at === "move"
    ? {
        // the move over the file refused
        refused: refusedHere,
        // the new options written in its place
        kept: isNew(after),
        // nothing said: the Save was kept
        quiet: naming().length === 0,
        no_temporary_left: left.length === 0,
      }
    : at === "write"
      ? {
          // the temporary's write refused, and nothing else
          refused: tally.writesRefused.length === 1,
          // reported, naming the phone
          said: named().length === 1,
          // the file as it was
          unchanged: before !== "" && after === before,
          no_temporary_left: left.length === 0,
        }
      : at === "full"
        ? {
            // the move over the file and the new options in its place refused
            refused: tally.writesRefused.filter((p) => p === file).length >= 2,
            said: named().length === 1,
            // the old options back: the file as it was, never empty
            unchanged: before !== "" && after === before,
            no_temporary_left: left.length === 0,
          }
        : {
            refused: refusedHere,
            // reported, naming the phone, and that its options before are lost
            said: named().length === 1 && named().every((n) => n.text.includes("lost")),
            // the next start puts the new options in its place: never an empty file for good
            restored: isNew(next),
            no_temporary_left: leftNext.length === 0,
          };
const r = {
  key,
  at,
  storage: ready.storage,
  refused: tally.writesRefused,
  notices: said,
  after: after.slice(0, 200),
  next: next.slice(0, 200),
  left,
  checks,
};
finish({ ...r, ok: Object.values(checks).every(Boolean) }, last);
