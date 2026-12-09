// SPDX-License-Identifier: MPL-2.0
// A phone's start whose options the storage refuses to write: the web core under Node on the OPFS stand-in
// (test/opfs.ts), a phone made from the image, then its storage refusing a step of the whole-file write of its
// `options.toml` (as a browser whose storage is full refuses, `QuotaExceededError`) while the phone starts (`open`: the
// core writes the options it starts with). The phone runs all the same. Prints one JSON line; exits 0 when it passed.
//
// `--at move` (the default) refuses the move of the whole-file write over `options.toml`, its last step: the core
// writes the options in place instead, and nothing is said. `--at write` refuses the write into its temporary before
// (what Chrome does with a full storage), told by its bytes (the options' text): the phone says once that its state could
// not be kept, as it says of any other file of its own, in plain words: a plain error, naming no phone's options as not
// kept (`options_not_kept` belongs to a Save's `remember` alone); the file is as it was.
//
//   node opfs-start-options.ts --wasm DIR --image FILE [--at move|write]

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const at = opt("--at") ?? "move";
if (!wasm || !image || (at !== "move" && at !== "write")) {
  console.error("usage: node opfs-start-options.ts --wasm DIR --image FILE [--at move|write]");
  process.exit(2);
}

/** The options' own text as the core writes it (`PhoneOptions::to_toml`'s first line): a temporary's bytes that are the
 *  options' file's. */
const OPTIONS_HEAD = new TextEncoder().encode("# ngfxe: the options this phone runs with");
const isOptions = (b: Uint8Array) => OPTIONS_HEAD.every((x, i) => b[i] === x);

let refusing = false;
const tally = installOpfs(new Map(), {
  refuse: (path, bytes) =>
    refusing &&
    (at === "move" ? bytes === undefined && path.endsWith("/options.toml") : bytes !== undefined && isOptions(bytes)),
});
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
core.on("notice", (n) => notices.push(n));
const ready = await core.ready();
const { key, options, folder } = await madePhone(core, image, "Refused at its start", { sound: false });
const file = `${folder}/options.toml`;
const text = (b: Uint8Array | undefined) => new TextDecoder().decode(b ?? new Uint8Array(0));
const before = text(opfsFiles().get(file));

// the storage full from now on for the phone's options: its start
refusing = true;
const from = notices.length;
const opened = await core.open(key, options).then(
  () => "running",
  (e: unknown) => `refused: ${e instanceof Error ? e.message : String(e)}`,
);
const naming = () => notices.slice(from).filter((n) => n.error && n.text.includes("could not be kept"));
// the notice (10 s at most: a silent core never sends it); where none is due, a moment for one
if (at === "move") await new Promise((ok) => setTimeout(ok, 1000));
else for (let i = 0; i < 100 && naming().length === 0; i++) await new Promise((ok) => setTimeout(ok, 100));
const said = notices.slice(from);
const after = text(opfsFiles().get(file));
const closed = new Promise<void>((ok) => {
  const off = core.on("state", (e) => {
    if (e.state === "closed") {
      off();
      ok();
    }
  });
});
core.close();
await Promise.race([closed, new Promise((ok) => setTimeout(ok, 10000))]);
const r = {
  key,
  at,
  storage: ready.storage,
  opened,
  refused: tally.writesRefused,
  notices: said,
  after: after.slice(0, 200),
  checks: {
    // the storage refused the options' file at the start (its move over it; or its temporary's write)
    refused: at === "move" ? tally.writesRefused.some((p) => p === file) : tally.writesRefused.length === 1,
    // the move refused: written in place, nothing said; the temporary's write refused: reported, naming no file
    said: at === "move" ? naming().length === 0 : naming().length === 1,
    // a plain error: no Save's options named as not kept
    plain: said.every((n) => n.options_not_kept == null && !n.text.includes("options.toml")),
    // the file whole: the options it started with, or as it was
    whole: before !== "" && after.startsWith("# ngfxe: the options this phone runs with"),
    // the phone ran all the same
    ran: opened === "running",
  },
};
finish({ ...r, ok: Object.values(r.checks).every(Boolean) }, core);
