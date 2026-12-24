// SPDX-License-Identifier: MPL-2.0
// A phone left in its first second starts again: the web core under Node on the OPFS stand-in (test/opfs.ts), a phone
// made from the image and opened keeping its memory, and a second later — before its first save, 10 s in — the
// process ended at once, as a page that goes away ends its core's worker: the storage kept is what the stand-in holds
// that moment (`opfsFiles`). A new core over that storage lists the phone as one that starts, its memory whole (the
// flash image's size, never an empty file), and runs it. Then an older ngfxe's leftover (the phone's `media/upp.nor`
// and `rtc.txt` as empty files, what its first start left when its page went away) is listed as a phone that starts
// too, runs from its image again, reports why, and has its memory whole soon after (waited for, 30 s at most: a loaded
// host writes it late), never any other size. Each step runs as its own process (this script again, `--phase`); prints
// one JSON line; exits 0 when it passed.
//
//   node opfs-leave.ts --wasm DIR --image FILE

import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import type { PhoneOptions } from "../src/generated/protocol.ts";
import { opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasmArg = opt("--wasm");
const imageArg = opt("--image");
if (!wasmArg || !imageArg) {
  console.error("usage: node opfs-leave.ts --wasm DIR --image FILE");
  process.exit(2);
}
const wasm: string = wasmArg;
const image: string = imageArg;
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

/** The stand-in's files written under `dir` (a browser's storage as the page left it). */
function keep(dir: string): void {
  for (const [path, bytes] of opfsFiles()) {
    const at = join(dir, ...path.split("/"));
    mkdirSync(dirname(at), { recursive: true });
    writeFileSync(at, bytes);
  }
}

/** The files under `dir`, by their paths from it. */
function kept(dir: string): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const walk = (d: string) => {
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      if (statSync(p).isDirectory()) walk(p);
      else out.set(relative(dir, p).split("\\").join("/"), new Uint8Array(readFileSync(p)));
    }
  };
  walk(dir);
  return out;
}

/** The phone's folder in the storage, from its key (`phone:<folder>`). */
const folderOf = (key: string) => `ngfxe/phones/${key.slice("phone:".length)}`;

/** A phone's options for a run here: its own, its memory kept, no sound. */
const runOptions = (o: PhoneOptions): PhoneOptions => ({ ...o, sound: false, keep_state: true });

/** How long an opened phone runs at least before its memory is looked at for the last time, ms. */
const RUNS_MS = 500;
/** How long a loaded host may take to write an opened phone's memory, ms. */
const WHOLE_WITHIN_MS = 30_000;

/** The size of the phone's memory once it has run `RUNS_MS` and its memory is its image's size; an empty file is given
 *  `WHOLE_WITHIN_MS` to become it. No file, or any other size, is the answer at once: no page may find it so. */
async function memoryOnceWhole(key: string): Promise<number | null> {
  const whole = statSync(image).size;
  const opened = performance.now();
  for (;;) {
    await sleep(20);
    const size = opfsFiles().get(`${folderOf(key)}/media/upp.nor`)?.length ?? null;
    if (size !== 0 && size !== whole) return size;
    if (performance.now() - opened >= (size === whole ? RUNS_MS : WHOLE_WITHIN_MS)) return size;
  }
}

/** The first process: the phone made, opened, and its process ended a second in (`dir`: where the storage is kept). */
async function first(dir: string): Promise<Record<string, unknown>> {
  installOpfs();
  const core = await startNodeCore(wasm, { store: "opfs" });
  await core.ready();
  await core.import([new File([new Uint8Array(readFileSync(image))], basename(image))]);
  const model = await core.library();
  const row = model.images.find((i) => i.why == null);
  if (!row) throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
  const options = runOptions(model.options.find(([k]) => k === row.key)?.[1] ?? model.defaults);
  const key = await core.makePhone(row.key, "Left early", options, "hle");
  await core.open(key, options);
  // a page left in its phone's first second: before its first save
  await sleep(1000);
  keep(dir);
  const files = opfsFiles();
  return {
    key,
    image: row.size,
    die: files.get(`${folderOf(key)}/media/upp.nor`)?.length ?? null,
  };
}

/** A later process over the kept storage (`empty`: the phone's memory and clock made empty files first): the phone's
 *  card, what opening it reported, its memory after. */
async function again(dir: string, key: string, empty: boolean): Promise<Record<string, unknown>> {
  const files = kept(dir);
  if (empty) {
    files.set(`${folderOf(key)}/media/upp.nor`, new Uint8Array(0));
    files.set(`${folderOf(key)}/rtc.txt`, new Uint8Array(0));
  }
  installOpfs(files);
  const core = await startNodeCore(wasm, { store: "opfs" });
  const notices: string[] = [];
  core.on("notice", (n) => notices.push(n.text));
  await core.ready();
  const model = await core.library();
  const card = model.phones.find((p) => p.key === key);
  const options = runOptions(model.options.find(([k]) => k === key)?.[1] ?? model.defaults);
  const opened = await core.open(key, options).then(
    () => "running",
    (e: unknown) => `refused: ${e instanceof Error ? e.message : String(e)}`,
  );
  const die = await memoryOnceWhole(key);
  const closed = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state === "closed") {
        off();
        ok();
      }
    });
  });
  core.close();
  await Promise.race([closed, sleep(30_000)]);
  return { card: card ? { why: card.why, memory: card.memory } : null, opened, die, notices };
}

const phase = opt("--phase");
if (phase !== undefined) {
  const dir = opt("--dir") ?? "";
  const key = opt("--key") ?? "";
  try {
    const r = phase === "first" ? await first(dir) : await again(dir, key, phase === "empty");
    process.stdout.write(`${JSON.stringify(r)}\n`);
  } catch (e) {
    process.stdout.write(`${JSON.stringify({ error: String(e instanceof Error ? (e.stack ?? e.message) : e) })}\n`);
  }
  // ended at once, as a worker is: nothing of the core runs after
  process.exit(0);
}

/** This script again, as a process of its own: its JSON line. */
function run(more: string[]): Record<string, unknown> {
  const me = fileURLToPath(import.meta.url);
  const out = spawnSync(process.execPath, [me, "--wasm", wasm, "--image", image, ...more], {
    encoding: "utf8",
    timeout: 300_000,
  });
  const line = out.stdout.split("\n").findLast((l) => l.startsWith("{"));
  return line ? (JSON.parse(line) as Record<string, unknown>) : { error: `no answer: ${out.stdout} ${out.stderr}` };
}

const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-opfs-leave-"));
const result: Record<string, unknown> = { ok: false };
try {
  const made = run(["--phase", "first", "--dir", dir]);
  result.first = made;
  const key = typeof made.key === "string" ? made.key : "";
  const after = run(["--phase", "again", "--dir", dir, "--key", key]);
  result.again = after;
  const repaired = run(["--phase", "empty", "--dir", dir, "--key", key]);
  result.empty = repaired;
  const size = made.image;
  const card = (r: Record<string, unknown>) => r.card as { why: string | null; memory: boolean } | null;
  result.checks = {
    // the phone's memory whole from its first second: the flash image's size, never an empty file
    whole_at_once: typeof size === "number" && made.die === size,
    // the next page lists it as one that starts, with its memory, and runs it
    starts_again: card(after)?.why == null && card(after)?.memory === true && after.opened === "running",
    // an older ngfxe's empty files: a phone that starts, from its image, told why, its memory whole after
    empty_is_no_memory:
      card(repaired)?.why == null &&
      card(repaired)?.memory === false &&
      repaired.opened === "running" &&
      repaired.die === size &&
      (repaired.notices as string[]).some((n) => n.includes("saved memory was empty")),
  };
  result.ok = Object.values(result.checks as Record<string, boolean>).every(Boolean);
} finally {
  rmSync(dir, { recursive: true, force: true });
  process.stdout.write(`${JSON.stringify(result)}\n`);
  process.exitCode = result.ok === true ? 0 : 1;
}
