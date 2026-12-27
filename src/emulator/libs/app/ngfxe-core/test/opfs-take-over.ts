// SPDX-License-Identifier: MPL-2.0
// What a tab still writes into a phone's folder as another tab takes the phone over: two web cores under Node, two tabs
// of one browser (test/opfs.ts, test/locks.ts). Tab A does one of the writes a page makes by itself, or starts the
// phone, and the storage is slow to answer one step of that write; meanwhile tab B takes the phone over as the page does
// (its lock stolen, then the phone started). A's step is answered at the worst moment: as B's start opens the phone's
// journal, its memory read already; or after a time, where B waits for A. A file of the phone's that B asks for before
// its start holds the folder is answered once A has written: a start that waits there says nothing of it, however fast
// the computer.
//
// It passes when nothing of A's is written once B's start holds the folder, when B asks for no file of the phone's
// before, when B runs the memory its folder holds (else B's changed blocks go into another memory than they were changed
// in), when A is told, and when B is told what it waits for. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-take-over.ts --wasm DIR --image FILE --at list|log|options|memory|start|stopping|stopped [--as webkit]
//
//   list     the list of the files that came with the phone, made when they are asked for
//   log      the phone's log, written about once a second
//   options  the options a page keeps half a second after a change
//   memory   the whole memory of a phone whose state could not be kept at its start, written again 15 s later
//   start    A's own start, its last files not written yet
//   stopping A's phone stopped, and still finishing what it writes: it ends there, and nothing of it is written
//   stopped  the last files of A's stopped phone
//
//   --as webkit the storage answers as Safari's does (test/opfs.ts)

import { gunzipSync } from "node:zlib";

import type { NgfxeCore } from "../src/api.ts";
import type { PhoneOptions } from "../src/generated/protocol.ts";
import { installLocks } from "./locks.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { asTab, installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const at = opt("--at") ?? "";
/** The file A writes, below the phone's folder; the step the storage is slow to answer, and the change of A's after which
 *  it is the one meant. */
const LATE: Record<string, [file: string, step: "move" | "handle", after?: string]> = {
  list: ["prebuilt.tsv", "move"],
  log: ["session.log", "handle"],
  options: ["options.toml", "move"],
  // what the journal left settled, the die is opened once more before it is written whole
  memory: ["media/upp.nor", "handle", "remove die.j0"],
  start: ["machine.txt", "move"],
  // no write of A's is waited for
  stopping: ["", "move"],
  stopped: ["rtc.txt", "move"],
};
const late = LATE[at];
if (!wasm || !image || !late) {
  console.error(
    "usage: node opfs-take-over.ts --wasm DIR --image FILE --at list|log|options|memory|start|stopping|stopped [--as webkit]",
  );
  process.exit(2);
}

/** How long A's step waits for B at most, how long B's waits for A's write, and how long anything here may take on any
 *  computer, ms. */
const LATE_MS = 6_000;
const HELD_MS = 3_000;
const MOST_MS = 120_000;
/** The time of its own by which A's phone has changed its memory since its start, ms. */
const CHANGED_MS = 60_000;
/** The time of its own at which A's phone is stopped, still writing as it starts (`stopping`), ms. */
const STARTED_MS = 1_000;

const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
/** Something that happens once, and is waited for. */
function moment(): { at: Promise<void>; now: () => void } {
  let now: () => void = () => undefined;
  const at = new Promise<void>((ok) => (now = ok));
  return { at, now };
}

/** What happened in the phone's folder, in its order: each tab's changes, and B's start holding it. */
const seen: { tab: string; what: string; file: string }[] = [];
let folder = "";
const file = (path: string) => (folder !== "" && path.startsWith(`${folder}/`) ? path.slice(folder.length + 1) : null);
/** Whether A's slow step is looked for, once `after` has been seen, and whether it was asked for. */
let armed = false;
let due = late[2] === undefined;
let asked = false;
/** B's start opening the phone's journal (`opened`: asked for), and A's late write made. */
let opened = false;
const opening = moment();
const written = moment();
/** The journal that does not open in A (`memory`), and whether B takes the phone over already. */
let refused = false;
let taking = false;
/** The phone's lock given since: first to the page's take-over, then to B's core; and whether B's start holds the folder. */
let given = 0;
let holding = false;
/** The files of the phone's B asked for before its start held the folder. */
const early: string[] = [];

installLocks((name) => {
  const of = folder.replace(/^ngfxe\//, "");
  if (!taking) return;
  if (name === `ngfxe-phone:${of}`) given++;
  if (name === `ngfxe-change:${of}` && given === 2 && !holding) {
    holding = true;
    seen.push({ tab: "B", what: "holds", file: "" });
  }
});
installOpfs(new Map(), {
  webkit: opt("--as") === "webkit",
  slow: (path, what, tab) => {
    const f = file(path);
    if (taking && !holding && tab === "B" && f !== null) {
      early.push(`${what} ${f}`);
      return Promise.race([written.at, sleep(LATE_MS + HELD_MS)]);
    }
    if (holding && !opened && tab === "B" && f === "die.j0" && what === "handle") {
      opened = true;
      opening.now();
      return Promise.race([written.at, sleep(HELD_MS)]);
    }
    if (!armed || !due || tab !== "A" || f !== late[0] || what !== late[1]) return 0;
    armed = false;
    asked = true;
    return Promise.race([opening.at, sleep(LATE_MS)]);
  },
  unreadable: (path, lookup, tab) => refused && !lookup && tab === "A" && /^die\.j[01]$/.test(file(path) ?? ""),
  changed: (tab, what, path) => {
    const f = file(path);
    if (f === null) return;
    seen.push({ tab, what, file: f });
    if (armed && tab === "A" && `${what} ${f}` === late[2]) due = true;
    if (asked && tab === "A" && f === late[0] && (what === "move" || what === "write")) written.now();
  },
});

async function until(what: string, f: () => boolean): Promise<void> {
  for (const t0 = performance.now(); !f(); await sleep(5)) {
    if (performance.now() - t0 > MOST_MS) throw new Error(`${what}: not in ${MOST_MS} ms`);
  }
}
const words: Record<"A" | "B", string[]> = { A: [], B: [] };
const tabs: NgfxeCore[] = [];
async function tab(name: "A" | "B", dir: string): Promise<NgfxeCore> {
  asTab(name);
  const core = await startNodeCore(dir, { store: "opfs" }, {}, undefined, name);
  tabs.push(core);
  core.on("notice", (n) => words[name].push(n.text));
  // a start given up ends in a state with its words
  core.on("state", ({ state }) => {
    if (typeof state === "object" && "refused" in state) words[name].push(...state.refused);
  });
  await core.ready();
  return core;
}
/** The file `name` taken out of the phone's folder, where it is there. */
async function without(name: string): Promise<void> {
  let dir = await navigator.storage.getDirectory();
  for (const part of folder.split("/")) dir = await dir.getDirectoryHandle(part);
  await dir.removeEntry(name).catch(() => undefined);
}
const result: Record<string, unknown> = { ok: false, at };
/** A's phone's own time, ms, and whether it is closed. */
let guest = 0;
let closed = false;

try {
  const a = await tab("A", wasm);
  const phone = await madePhone(a, image, "Taken over");
  folder = phone.folder;
  const options: PhoneOptions = { ...phone.options, sound: false, keep_state: true };
  // a state of its own kept first, so that B starts from the phone's own memory
  await ranAMoment(a, phone.key, options, false);
  const b = await tab("B", wasm);
  await b.refresh();

  refused = at === "memory";
  if (at === "start") {
    armed = true;
    a.open(phone.key, options).catch(() => undefined);
  } else if (at === "stopping") {
    a.on("status", (s) => (guest = s.guest_ms));
    a.on("state", ({ state }) => (closed = state === "closed"));
    await a.open(phone.key, options);
    await until("A's phone writing as it starts", () => guest > STARTED_MS);
    a.close();
    await sleep(200);
    asked = true;
  } else {
    a.on("status", (s) => (guest = s.guest_ms));
    await a.open(phone.key, options);
    a.command({ cmd: "full_speed", on: true });
    if (at === "memory") {
      await until("A says its state is not kept", () => words.A.some((x) => x.includes("can't be kept")));
      // the phone changes its memory first about 27 s of its own time after its start
      await until("A's phone past its first change", () => guest > CHANGED_MS);
    }
    await sleep(3000);
    refused = false;
    // the page makes the list by itself some time after the phone was made: one that is there is not made again
    if (at === "list") await without(late[0]);
    armed = true;
    if (at === "list") a.openFiles(phone.key);
    if (at === "stopped") a.close();
    if (at === "options") a.remember(phone.key, { ...options, lcd_strength: 50 });
  }
  await until(`A's ${late[0]} on its way`, () => asked);

  // the page's take-over (`core/owner.ts`), then its start
  const from = seen.length;
  const finishing = !closed;
  taking = true;
  const { locks } = navigator as unknown as {
    locks: { request(name: string, options: object, then: () => void): Promise<unknown> };
  };
  await locks.request(`ngfxe-phone:${folder.replace(/^ngfxe\//, "")}`, { steal: true }, () => undefined);
  const t0 = performance.now();
  await b.open(phone.key, options);
  result.b_opened_ms = Math.round(performance.now() - t0);
  // long enough for A's late write, and before B's phone, at its own speed, makes the first of its changes
  await sleep(Math.max(1500, LATE_MS + 1500 - (performance.now() - t0)));

  const since = seen.slice(from);
  const holds = since.findIndex((x) => x.tab === "B" && x.what === "holds");
  const after = since.slice(holds + 1).filter((x) => x.tab === "A");
  // the copy B's start kept of the memory it runs (`replays/<n>/start.nor`, or packed), against the folder's
  const files = opfsFiles();
  const copies = [...files.keys()].filter((p) => /\/replays\/\d+\/start\.nor(\.gz)?$/.test(p) && file(p) !== null);
  copies.sort((x, y) => Number(/replays\/(\d+)/.exec(x)?.[1]) - Number(/replays\/(\d+)/.exec(y)?.[1]));
  const kept = files.get(`${folder}/media/upp.nor`) ?? new Uint8Array(0);
  const copy = copies.at(-1) ?? "";
  const bytes = files.get(copy) ?? new Uint8Array(0);
  const ran = copy.endsWith(".gz") ? gunzipSync(bytes) : bytes;
  let differ = 0;
  for (let i = 0; i < Math.max(ran.length, kept.length); i += 0x2_0000) {
    if (Buffer.compare(ran.subarray(i, i + 0x2_0000), kept.subarray(i, i + 0x2_0000)) !== 0) differ++;
  }
  result.b_early = early;
  result.a_before = since
    .slice(0, Math.max(0, holds))
    .filter((x) => x.tab === "A")
    .map((x) => `${x.what} ${x.file}`);
  result.a_after = after.map((x) => `${x.what} ${x.file}`);
  result.blocks_that_differ = differ;
  result.words = words;
  const checks = {
    b_holds_the_folder: holds >= 0,
    b_asks_nothing_before: early.length === 0,
    // one still finishing what it writes writes no more of it
    a_wrote_it: at === "stopping" ? finishing : since.some((x) => x.tab === "A" && x.file === late[0]),
    nothing_of_a_after: holds >= 0 && after.length === 0,
    b_runs_what_is_kept: ran.length > 0 && differ === 0,
    // a phone that is closed already has nobody to tell, and one that writes nothing is not waited for
    a_told: at === "stopped" || words.A.includes("This phone was taken over in another tab."),
    b_told: at === "stopping" || words.B.some((x) => x.includes("still writing this phone's files")),
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
  result.words = words;
  result.seen = seen.slice(-30).map((x) => `${x.tab} ${x.what} ${x.file}`);
}
const [first, ...others] = tabs;
if (first === undefined) throw new Error(`no core started: ${String(result.error)}`);
for (const core of others) core.dispose();
finish(result, first);
