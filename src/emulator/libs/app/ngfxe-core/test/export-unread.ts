// SPDX-License-Identifier: MPL-2.0
// Export and Duplicate of a phone whose files do not all read: the web core under Node on the OPFS stand-in
// (test/opfs.ts). A phone is made and run, and its folder taken as a page that went away mid-commit left it: the newest
// record whole in the journal, its first block not yet right in the die. A new core over that storage then exports the
// phone while the stand-in refuses (`installOpfs`'s `unreadable`):
//
//   read       the journal's files, for good
//   lookup     the journal's files' lookups, for good (a lookup that fails is not a file that is not there)
//   die        the die's lookup, for good
//   duplicate  as `read`, the phone duplicated
//   while      the journal's files, for 3 s
//   options    its options, for good
//   folder     the lookup of the folder its memory is in, for good
//
// Each refusal for good ends in an error naming the file, said once, after the 10 s it is asked for again: no zip, no
// copy, never the die without its record or the flash image in its place, and never a zip that lacks a file of the
// phone's. After the 3 s the zip comes, its die, card and clock those of the record. At last the browser deletes the
// site's files: no zip. Prints one JSON line; exits 0 when it passed.
//
//   node export-unread.ts --wasm DIR --image FILE

import { createHash } from "node:crypto";
import { inflateRawSync } from "node:zlib";

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { clearOpfs, installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node export-unread.ts --wasm DIR --image FILE");
  process.exit(2);
}
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const same = (a: Uint8Array | undefined, b: Uint8Array | undefined) =>
  a !== undefined && b !== undefined && Buffer.compare(a, b) === 0;

/** How long a refused file is asked for again (the core's `REFUSED_MS`), and the margin an answer after it has, ms. */
const REFUSED_MS = 10_000;
const MARGIN_MS = 10_000;

/** A journal's record (`ngfxe_app_shell::journal::encode`): its blocks, each with its place in the die, and the files
 *  kept with it. */
interface JournalRecord {
  seq: bigint;
  blocks: { at: number; bytes: Uint8Array }[];
  files: Map<string, Uint8Array>;
}

/** The record a journal file holds, where it is whole. */
function recordOf(file: Uint8Array): JournalRecord | null {
  const b = Buffer.from(file);
  if (b.length < 96 || b.toString("latin1", 0, 4) !== "NGJ2") return null;
  const body = b.subarray(0, -32);
  if (Buffer.compare(createHash("sha256").update(body).digest(), b.subarray(-32)) !== 0) return null;
  const [len, block, count, kept] = [
    Number(b.readBigUInt64LE(12)),
    b.readUInt32LE(20),
    b.readUInt32LE(24),
    b.readUInt32LE(28),
  ];
  let at = 64 + 4 * count;
  const blocks: JournalRecord["blocks"] = [];
  for (let k = 0; k < count; k++) {
    const from = b.readUInt32LE(64 + 4 * k) * block;
    const n = Math.min(from + block, len) - from;
    blocks.push({ at: from, bytes: new Uint8Array(b.subarray(at, at + n)) });
    at += n;
  }
  const files = new Map<string, Uint8Array>();
  for (let k = 0; k < kept; k++) {
    const name = at + 8 + b.readUInt32LE(at);
    const end = name + b.readUInt32LE(at + 4);
    files.set(b.toString("utf8", at + 8, name), new Uint8Array(b.subarray(name, end)));
    at = end;
  }
  return { seq: b.readBigUInt64LE(4), blocks, files };
}

/** The newest whole record of the phone folder `folder` among `files`. */
function newest(files: ReadonlyMap<string, Uint8Array>, folder: string): JournalRecord | null {
  const all = ["die.j0", "die.j1"].map((n) => recordOf(files.get(`${folder}/${n}`) ?? new Uint8Array(0)));
  return all.reduce((a, r) => (a === null || (r !== null && r.seq > a.seq) ? r : a), null);
}

/** A zip's files, by their paths under its one folder. */
async function unzipped(zip: Blob): Promise<Map<string, Uint8Array>> {
  const b = Buffer.from(await zip.arrayBuffer());
  const out = new Map<string, Uint8Array>();
  const end = b.lastIndexOf("PK\x05\x06", undefined, "latin1");
  let at = b.readUInt32LE(end + 16);
  for (let i = 0; i < b.readUInt16LE(end + 10); i++) {
    const [name, extra, comment] = [b.readUInt16LE(at + 28), b.readUInt16LE(at + 30), b.readUInt16LE(at + 32)];
    const local = b.readUInt32LE(at + 42);
    const from = local + 30 + b.readUInt16LE(local + 26) + b.readUInt16LE(local + 28);
    const raw = b.subarray(from, from + b.readUInt32LE(at + 20));
    const path = b.toString("utf8", at + 46, at + 46 + name).replace(/^[^/]*\//, "");
    out.set(path, new Uint8Array(b.readUInt16LE(at + 10) === 0 ? raw : inflateRawSync(raw)));
    at += 46 + name + extra + comment;
  }
  return out;
}

// the first session: the phone run until a commit that wrote blocks into its die, its folder taken then
installOpfs();
const first = await startNodeCore(wasm, { store: "opfs" });
await first.ready();
const { key, options, folder } = await madePhone(first, image, "Unread");
await ranAMoment(first, key, options, true);
let kept = opfsFiles();
let record = newest(kept, folder);
for (let i = 0; i < 240 && !(record && record.blocks.length > 0); i++) {
  await sleep(250);
  kept = opfsFiles();
  record = newest(kept, folder);
}
const closed = new Promise<void>((ok) => {
  first.on("state", (e) => {
    if (e.state === "closed") ok();
  });
});
first.close();
await Promise.race([closed, sleep(30_000)]);
first.dispose();
const diePath = `${folder}/media/upp.nor`;
const die = kept.get(diePath);
const [torn] = record?.blocks ?? [];
if (!record || !die || !torn) {
  process.stdout.write(`${JSON.stringify({ ok: false, error: "no commit of the running phone's in 60 s" })}\n`);
  process.exit(1);
}
const committed = die.slice();
for (const x of record.blocks) committed.set(x.bytes, x.at);
const cut = committed.slice();
cut.fill(0x5a, torn.at, torn.at + torn.bytes.length);
kept.set(diePath, cut);

/** What the stand-in refuses now. The journal or the die until the zip of its record is made: a listing that reads both
 *  finishes the cut commit. */
let refusing: "read" | "lookup" | "die" | "options" | "folder" | null = "read";
installOpfs(kept, {
  aged: true,
  unreadable: (path, lookup) => {
    if (refusing === "die") return lookup && path === diePath;
    if (refusing === "options") return !lookup && path === `${folder}/options.toml`;
    if (refusing === "folder") return lookup && path === `${folder}/media`;
    return /\/die\.j[01]$/.test(path) && refusing === (lookup ? "lookup" : "read");
  },
});
const core = await startNodeCore(wasm, { store: "opfs" });
const notices: Notice[] = [];
const zips: string[] = [];
core.on("notice", (n) => notices.push(n));
core.on("download", (d) => zips.push(d.name));
const result: Record<string, unknown> = { ok: false };
const checks: Record<string, boolean> = {};
try {
  const ready = await core.ready();
  result.storage = ready.storage;
  await core.library();
  const untouched = () => {
    const now = opfsFiles();
    return ["media/upp.nor", "die.j0", "die.j1"].every((n) => {
      const was = kept.get(`${folder}/${n}`);
      return was === undefined ? !now.has(`${folder}/${n}`) : same(now.get(`${folder}/${n}`), was);
    });
  };
  checks.the_cut_commit_waits = untouched();
  const refused = {
    read: ["read", /^Export: the phone's memory did not read: die\.j0: .+: nothing exported$/],
    lookup: ["lookup", /^Export: the phone's memory did not read: die\.j0: .+: nothing exported$/],
    die: ["die", /^Export: the phone's memory did not read: upp\.nor: .+: nothing exported$/],
    duplicate: ["read", /^The phone was not duplicated: the phone's memory did not read: die\.j0: .+$/],
    options: ["options", /^Export: options\.toml did not read: .+: nothing exported$/],
    folder: ["folder", /^Export: the phone's files were not listed: .+: nothing exported$/],
  } as const;
  const refuses = async (name: keyof typeof refused) => {
    const [what, words] = refused[name];
    refusing = what;
    const from = notices.length;
    const t0 = performance.now();
    const asked: Promise<unknown> = name === "duplicate" ? core.copyPhone(key, "Unread copy") : core.exportPhone(key);
    const ended = await Promise.race([
      asked.then(
        () => ({ how: "made", text: "" }),
        (e: unknown) => ({ how: "refused", text: e instanceof Error ? e.message : String(e) }),
      ),
      sleep(REFUSED_MS + MARGIN_MS).then(() => ({ how: "none", text: "no answer" })),
    ]);
    const ms = Math.round(performance.now() - t0);
    const said = notices.slice(from).filter((n) => n.error);
    result[name] = { ...ended, ms, said: said.map((n) => n.text) };
    checks[`${name}_refused_in_words`] = ended.how === "refused" && words.test(ended.text);
    checks[`${name}_after_its_time`] = ms >= REFUSED_MS;
    checks[`${name}_said_once`] = said.length === 1 && said[0]?.text === ended.text;
  };
  for (const name of ["read", "lookup", "die", "duplicate"] as const) await refuses(name);
  checks.no_zip = zips.length === 0;
  const others = [...opfsFiles().keys()].filter((p) => p.startsWith("ngfxe/phones/") && !p.startsWith(`${folder}/`));
  checks.no_copy = others.length === 0;
  checks.still_untouched = untouched();
  refusing = "read";
  setTimeout(() => {
    refusing = null;
  }, 3000);
  const t0 = performance.now();
  const out = await core.exportPhone(key);
  const files = "blob" in out ? await unzipped(out.blob) : new Map<string, Uint8Array>();
  result.while = { ms: Math.round(performance.now() - t0), files: [...files.keys()] };
  checks.while_the_committed_die = same(files.get("media/upp.nor"), committed);
  checks.while_the_records_files =
    record.files.size > 0 && [...record.files].every(([name, bytes]) => same(files.get(name), bytes));
  checks.while_no_journal = ![...files.keys()].some((n) => n.startsWith("die.j"));
  const given = zips.length;
  for (const name of ["options", "folder"] as const) await refuses(name);
  checks.no_zip_after = zips.length === given;
  refusing = null;
  clearOpfs();
  const gone = await core.exportPhone(key).then(
    () => "made",
    (e: unknown) => (e instanceof Error ? e.message : String(e)),
  );
  result.gone = gone;
  checks.gone_refused_in_words = /^Export: .+ in this browser's storage: nothing exported$/.test(gone);
  checks.gone_no_zip = zips.length === given;
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.checks = checks;
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  finish(result, core);
}
