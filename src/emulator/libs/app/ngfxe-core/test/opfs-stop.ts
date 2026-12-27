// SPDX-License-Identifier: MPL-2.0
// A phone whose page goes away at any moment of its first session starts again: the web core under Node on the OPFS
// stand-in (test/opfs.ts). A phone is made from the image (with its NAND beside it, where it has one), run a moment and
// stopped, its last save in the journal's first file, and the storage is kept as it was before each file was changed,
// and after the first change within a file that is written in place: what a browser keeps when its page is closed there.
// Over each of these a new core lists the phone as one that starts and runs it, from a memory whose parts are of one
// moment: the phone's image, or a state kept whole (the copies the new session keeps of what it started from say which).
// A phone with a NAND whose file is not there, as an earlier ngfxe left it when its page closed in the first Stop, is
// refused in plain words, and its other memory file stays as it is. One whose older save alone is left in the journal
// starts from the newest, which its memory has. Each step runs as its own process (this script again, `--phase`);
// prints one JSON line; exits 0 when it passed.
//
//   node opfs-stop.ts --wasm DIR --image FILE [--nand FILE] [--family NAME] [--ms N] [--then DIR]
//
// `--then`: another web build the phone is started again with, over what `--wasm`'s left.

import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";

import type { NgfxeCore } from "../src/api.ts";
import type { PhoneOptions } from "../src/generated/protocol.ts";
import { opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasmArg = opt("--wasm");
const imageArg = opt("--image");
if (!wasmArg || !imageArg) {
  console.error("usage: node opfs-stop.ts --wasm DIR --image FILE [--nand FILE] [--family NAME] [--ms N] [--then DIR]");
  process.exit(2);
}
const wasm: string = wasmArg;
const image: string = imageArg;
const nand = opt("--nand");
const family = opt("--family");
const then = opt("--then") ?? wasm;
/** How long the first session runs at full speed, ms. */
const RUNS_MS = Number(opt("--ms") ?? 3000);
/** How many first sessions are made at most. */
const FIRSTS = 6;
/** How many of the later processes run at once. */
const AT_ONCE = 4;
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const sha = (b: Uint8Array) => createHash("sha256").update(b).digest("hex").slice(0, 16);

/** A moment the page may go away at: when (`stage`), what had just happened, and the storage's files by the names their
 *  bytes are kept under. */
interface Cut {
  stage: string;
  at: string;
  files: Record<string, string>;
  /** A part of the phone's memory is gone: its start is refused. */
  lost?: boolean;
  /** The phone's memory is as the Stop left it. */
  ends?: boolean;
}

/** What the first process made. */
interface Made {
  key: string;
  cuts: Cut[];
  /** The phone's memory (its die and its NAND) as its first start wrote it, and as its Stop left it. */
  first: string;
  last: string;
  /** Its memory at each moment a journal file was about to be written anew: the state kept before is whole in it then. */
  whole: string[];
  /** The journal file the last save went into. */
  newest: string;
  order: string[];
}

const start = (dir: string): Promise<NgfxeCore> =>
  startNodeCore(dir, { store: "opfs", dsp: "lle", ...(family ? { family } : {}) });
const runOptions = (o: PhoneOptions): PhoneOptions => ({ ...o, sound: false, keep_state: true });

/** The phone closed, its files written and the library listed again. */
async function stopped(core: NgfxeCore): Promise<void> {
  const closed = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state === "closed") {
        off();
        ok();
      }
    });
  });
  core.close();
  await Promise.race([closed, sleep(60_000)]);
  await core.refresh();
}

/** The files a phone's own run makes that no start needs: its logs. */
const isLog = (path: string) => /\.(log|ngrl)$/.test(path);
/** A path without the numbers of its temporaries. */
const plain = (path: string) =>
  path.replace(/^ngfxe\//, "").replace(/zz-\d+|\.writing\/[^~]*/, (m) => m.replace(/\d+/g, "N"));

/** The first process: the phone made, run and stopped, the storage kept at each moment. */
async function first(dir: string): Promise<Made> {
  let stage = "";
  let last = "";
  const cuts: Cut[] = [];
  const order: string[] = [];
  const names = new Map<string, string>();
  const wholes: Record<string, string>[] = [];
  const seen = new Map<string, number>();
  let newest = "";
  let blobs = 0;
  /** The files as they are now, those in `again` kept anew; without what was just done to the file `but`. */
  const hold = (again: ReadonlySet<string>, but?: string) => {
    const there = new Set<string>();
    const bytes = opfsFiles((p) => {
      there.add(p);
      return p !== but && (again.has(p) || !names.has(p));
    });
    if (but === undefined) for (const p of [...names.keys()]) if (!there.has(p)) names.delete(p);
    for (const [p, b] of bytes) {
      const name = `b${String(blobs++)}`;
      writeFileSync(join(dir, name), b);
      names.set(p, name);
    }
  };
  /** The storage kept as it is: the first time for each step, and a few times for those of the phone's memory. */
  const cut = (at: string) => {
    const id = `${stage} ${at}`;
    const n = seen.get(id) ?? 0;
    seen.set(id, n + 1);
    if (n < (/\/(media\/|die\.j)/.test(at) ? 3 : 1)) cuts.push({ stage, at, files: Object.fromEntries(names) });
  };
  installOpfs(new Map(), {
    changed: (_tab, what, path) => {
      if (stage === "" || isLog(path)) return;
      if (what === "write" && /\/die\.j[01]$/.test(path)) newest = basename(path);
      if (path !== last) {
        // the file changed until now is through: the storage as it was before this one changed
        hold(new Set([last]), path);
        if (/\/die\.j[01]$/.test(path)) wholes.push(Object.fromEntries(names));
        cut(`before ${what} ${plain(path)}`);
        order.push(`${stage}: ${what} ${plain(path)}`);
        last = path;
        hold(new Set([path]));
        cut(`within ${plain(path)}`);
      }
      held.add(path);
    },
  });
  const held = new Set<string>();
  const core = await start(wasm);
  await core.ready();
  const picked = [image, ...(nand ? [nand] : [])].map((f) => ({
    file: new File([new Uint8Array(readFileSync(f))], basename(f)),
    path: basename(f),
  }));
  await core.import(picked);
  const model = await core.library();
  const row = model.images.find((i) => i.why == null);
  if (!row) throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
  const options = runOptions(model.options.find(([k]) => k === row.key)?.[1] ?? model.defaults);
  const key = await core.makePhone(row.key, "Stopped", options, "lle");
  await core.refresh();
  hold(new Set());
  stage = "start";
  await core.open(key, options);
  core.command({ cmd: "full_speed", on: true });
  stage = "run";
  await sleep(RUNS_MS);
  // a pause saves too: the journal's second file has a save when the Stop's goes into the first
  for (let n = 0; n < 5 && newest !== "die.j1"; n++) {
    core.command({ cmd: "pause" });
    await sleep(300);
    core.command({ cmd: "resume" });
    // past the next second of the clock, which is saved with the memory
    await sleep(1200);
  }
  stage = "stop";
  await stopped(core);
  hold(held);
  cut("all written");
  const folder = `ngfxe/phones/${key.slice("phone:".length)}/media/`;
  const part = (name: string | undefined) => (name === undefined ? "none" : sha(readFileSync(join(dir, name))));
  const pair = (files: Record<string, string>) =>
    `${part(files[`${folder}upp.nor`])} ${part(files[`${folder}upp.nand`])}`;
  const begun = cuts.find((c) => c.files[`${folder}upp.nor`] !== undefined);
  const whole = cuts.at(-1);
  // what an earlier ngfxe left where its page closed as a Stop let the journal go: the newest save's file gone, and the
  // older one beside a memory that has both
  const full = (c: Cut) =>
    ["die.j0", "die.j1"].every((j) => {
      const name = Object.entries(c.files).find(([p]) => p.endsWith(`/${j}`))?.[1];
      return name !== undefined && statSync(join(dir, name)).size > 0;
    });
  const both = cuts.findLast((c) => c.stage === "stop" && c.at.startsWith("before ") && full(c));
  if (both && newest === "die.j0")
    cuts.push({
      stage: "older",
      at: "the newest save's file let go first",
      files: Object.fromEntries(Object.entries(both.files).filter(([p]) => !p.endsWith("/die.j0"))),
      ends: true,
    });
  if (nand && begun && whole)
    // what an earlier ngfxe left: the die with no NAND beside it, before the first Stop's record and after it
    for (const [at, c, journal] of [
      ["the NAND never written, no record", begun, false],
      ["the NAND never written", whole, true],
    ] as const)
      cuts.push({
        stage: "older",
        at,
        files: Object.fromEntries(
          Object.entries(c.files).filter(([p]) => p !== `${folder}upp.nand` && (journal || !/die\.j[01]$/.test(p))),
        ),
        lost: true,
      });
  return {
    key,
    cuts,
    first: begun ? pair(begun.files) : "none",
    last: pair(whole?.files ?? {}),
    whole: [...new Set(wholes.map(pair))],
    newest,
    order,
  };
}

/** A later process over the storage of the cut `n`: what its page says of the phone, whether it runs, from what, and
 *  whether its first memory file is as it was. */
async function again(dir: string, key: string, n: number): Promise<Record<string, unknown>> {
  const { cuts } = JSON.parse(readFileSync(join(dir, "made.json"), "utf8")) as Made;
  const c = cuts[n];
  if (!c) throw new Error(`no cut ${String(n)}`);
  installOpfs(new Map(Object.entries(c.files).map(([p, b]) => [p, new Uint8Array(readFileSync(join(dir, b)))])), {
    aged: true,
  });
  const core = await start(then);
  const notices: string[] = [];
  core.on("notice", (x) => notices.push(x.text));
  await core.ready();
  const model = await core.library();
  const card = model.phones.find((p) => p.key === key);
  const options = runOptions(model.options.find(([k]) => k === key)?.[1] ?? model.defaults);
  const opened = await core.open(key, options).then(
    () => "running",
    (e: unknown) => `refused: ${e instanceof Error ? e.message : String(e)}`,
  );
  await sleep(300);
  const replays = `ngfxe/phones/${key.slice("phone:".length)}/replays/`;
  const files = opfsFiles((p) => p.startsWith(replays) && /start\.(nor|nand)(\.gz)?$/.test(p));
  const newest = Math.max(0, ...[...files.keys()].map((p) => Number(p.slice(replays.length).split("/")[0])));
  const part = (m: string) => {
    // as it is while the phone runs, or packed
    const at = `${replays}${String(newest)}/start.${m}`;
    const b = files.get(at);
    const gz = files.get(`${at}.gz`);
    return b ? sha(b) : gz ? sha(gunzipSync(gz)) : "none";
  };
  const from = newest === 0 ? "image" : `${part("nor")} ${part("nand")}`;
  const nor = `ngfxe/phones/${key.slice("phone:".length)}/media/upp.nor`;
  const [was, now] = [c.files[nor], opfsFiles((p) => p === nor).get(nor)];
  const stays = was !== undefined && now !== undefined && sha(readFileSync(join(dir, was))) === sha(now);
  return { why: card ? card.why : "no card", opened, from, notices, stays };
}

const phase = opt("--phase");
if (phase !== undefined) {
  const dir = opt("--dir") ?? "";
  try {
    if (phase === "first") writeFileSync(join(dir, "made.json"), JSON.stringify(await first(dir)));
    const r = phase === "first" ? { made: true } : await again(dir, opt("--key") ?? "", Number(opt("--cut")));
    process.stdout.write(`${JSON.stringify(r)}\n`);
  } catch (e) {
    process.stdout.write(`${JSON.stringify({ error: String(e instanceof Error ? (e.stack ?? e.message) : e) })}\n`);
  }
  // ended at once, as a worker is: nothing of the core runs after
  process.exit(0);
}

/** This script again, as a process of its own: its JSON line. */
function run(more: string[]): Promise<Record<string, unknown>> {
  const args = [
    "--wasm",
    wasm,
    "--image",
    image,
    ...(nand ? ["--nand", nand] : []),
    ...(family ? ["--family", family] : []),
  ];
  if (then !== wasm) args.push("--then", then);
  const p = spawn(process.execPath, [fileURLToPath(import.meta.url), ...args, "--ms", String(RUNS_MS), ...more], {
    timeout: 300_000,
  });
  let out = "";
  let err = "";
  p.stdout.on("data", (b: Buffer) => (out += b.toString()));
  p.stderr.on("data", (b: Buffer) => (err += b.toString()));
  return new Promise((ok) => {
    p.on("close", () => {
      const line = out.split("\n").findLast((l) => l.startsWith("{"));
      ok(line ? (JSON.parse(line) as Record<string, unknown>) : { error: `no answer: ${out} ${err}` });
    });
  });
}

const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-opfs-stop-"));
mkdirSync(dir, { recursive: true });
const result: Record<string, unknown> = { ok: false };
try {
  // the last save goes into either journal file, as the moment has it: a first session is made until it is the first
  let at = "";
  let made: Made | undefined;
  for (let n = 0; n < FIRSTS && made?.newest !== "die.j0"; n++) {
    if (at !== "") rmSync(at, { recursive: true, force: true });
    at = join(dir, String(n));
    mkdirSync(at);
    const r = await run(["--phase", "first", "--dir", at]);
    if (r.made !== true) throw new Error(JSON.stringify(r));
    made = JSON.parse(readFileSync(join(at, "made.json"), "utf8")) as Made;
  }
  if (!made) throw new Error("no first session");
  const { key, cuts } = made;
  const seen: Record<string, unknown>[] = [];
  let next = 0;
  await Promise.all(
    Array.from({ length: AT_ONCE }, async () => {
      for (let n = next++; n < cuts.length; n = next++) {
        const a = await run(["--phase", "again", "--dir", at, "--key", key, "--cut", String(n)]);
        seen[n] = {
          stage: cuts[n]?.stage,
          at: cuts[n]?.at,
          lost: cuts[n]?.lost === true,
          ends: cuts[n]?.ends === true,
          ...a,
        };
      }
    }),
  );
  const whole = ["image", made.first, made.last, ...made.whole];
  const lost = seen.filter((s) => s.lost === true);
  const refused = (s: Record<string, unknown>) =>
    /^refused: .*its NAND, so it wasn't started and nothing was changed\. .*reset it to its factory state\.$/.test(
      String(s.opened),
    );
  result.order = made.order;
  result.first = made.first;
  result.last = made.last;
  result.whole = made.whole;
  result.newest = made.newest;
  result.cuts = seen;
  result.checks = {
    // a page closed at any moment leaves a phone that starts
    starts: seen.every((s) => s.lost === true || (s.why == null && s.opened === "running")),
    // from a memory of one moment
    whole: seen.every((s) => whole.includes(String(s.from))),
    // the older save was in the journal's second file, the one let go last by its name alone
    turned: made.newest === "die.j0",
    // one whose older save is left alone starts from the newest all the same
    ends: seen.some((s) => s.ends === true) && seen.every((s) => s.ends !== true || s.from === made.last),
    // one that lost its NAND is refused, before a file of that start is made, and keeps what it has
    refused: lost.length === (nand ? 2 : 0) && lost.every((s) => refused(s) && s.from === "image" && s.stays === true),
    // what was kept whole is what the phone starts from
    kept:
      seen.findLast((s) => s.lost !== true && s.ends !== true)?.from === made.last &&
      made.last !== made.first &&
      !made.last.startsWith("none"),
  };
  result.ok = Object.values(result.checks as Record<string, boolean>).every(Boolean);
} catch (e) {
  result.error = String(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  rmSync(dir, { recursive: true, force: true });
  process.stdout.write(`${JSON.stringify(result)}\n`);
  process.exitCode = result.ok === true ? 0 : 1;
}
