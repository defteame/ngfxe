// SPDX-License-Identifier: MPL-2.0
// The browser deletes the site's files while a phone runs from them, as Chrome does on a full disk or when a person
// clears the site's data: the web core under Node on the OPFS stand-in (test/opfs.ts, `clearOpfs`). The phone goes on
// and its page is told that its state is not kept; then it is stopped (`--then stop`), after an export made from the
// phone itself, which a page loaded anew takes in and starts; or another tab that still lists it takes it over (`--then
// taken`), the files deleted in the middle of a write to the phone's log. No file the browser has deleted is closed:
// Chrome never comes back from that, and the phone would stand still for good.
//
// The core asks for a file before it closes it. Where nothing is deleted and the browser refuses that (`--then
// refused`), or takes two seconds over it (`--then late`), every save of the running phone is kept as ever, and once it
// is stopped its files are closed: another tab starts it. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-cleared.ts --wasm DIR --image FILE [--then stop|taken|refused|late]

import { statSync } from "node:fs";

import type { NgfxeCore } from "../src/api.ts";
import { installLocks } from "./locks.ts";
import { finish, madePhone, opt, startNodeCore, unzipped } from "./node-core.ts";
import { asTab, clearOpfs, installOpfs } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const then = opt("--then") ?? "stop";
if (!wasm || !image || !["stop", "taken", "refused", "late"].includes(then)) {
  console.error("usage: node opfs-cleared.ts --wasm DIR --image FILE [--then stop|taken|refused|late]");
  process.exit(2);
}
const deleted = then === "stop" || then === "taken";
/** How long the phone runs before the deletion, and on after its page was told, ms of its own time. */
const RUNS_MS = 30_000;
/** How many saves are made while the browser refuses to give a file, or is late. */
const SAVES = 3;
const LATE_MS = 2_000;
/** How long anything here may take on any computer, ms. */
const MOST_MS = 120_000;

const sleep = (ms: number) => new Promise<void>((ok) => setTimeout(ok, ms));
async function until(what: string, f: () => boolean): Promise<void> {
  const t0 = performance.now();
  while (!f()) {
    if (performance.now() - t0 > MOST_MS) throw new Error(`${what}: not in ${String(MOST_MS)} ms`);
    await sleep(20);
  }
}

installLocks();
/** Each file asked for while it was open, and whether the browser's trouble with that has begun. */
const asked: string[] = [];
let trouble = false;
/** Called at the next write to the phone's log, while its file is open. */
let atLog: (() => void) | null = null;
const tally = installOpfs(new Map(), {
  changed: (_tab, what, path) => {
    if (what === "write" && path.endsWith("/session.log")) atLog?.();
  },
  askedOpen: async (path) => {
    asked.push(path);
    if (!trouble) return;
    if (then === "late") await sleep(LATE_MS);
    if (then === "refused") throw new DOMException("The requested file could not be read.", "NotReadableError");
  },
});
const words: string[] = [];
let guest = 0;
let saves = 0;
let closed = false;
const tab = async (name: string): Promise<NgfxeCore> => {
  asTab(name);
  const core = await startNodeCore(wasm, { store: "opfs" }, {}, undefined, name);
  await core.ready();
  return core;
};
const a = await tab("A");
a.on("notice", (n) => words.push(n.text));
a.on("status", (s) => (guest = s.guest_ms));
a.on("stats", (s) => (saves = s.persists));
a.on("state", ({ state }) => (closed = state === "closed"));
const phone = await madePhone(a, image, "Cleared", { sound: false, keep_state: true });
if (then === "stop") {
  // a memory card was taken out of it before: its file lies beside the phone's memory
  let dir = await navigator.storage.getDirectory();
  for (const part of `${phone.folder}/media`.split("/")) dir = await dir.getDirectoryHandle(part, { create: true });
  const card = await (await dir.getFileHandle("upp.mmc.out", { create: true })).createWritable();
  await card.write(new Uint8Array(512));
  await card.close();
}
const b = then === "stop" ? null : await tab("B");
await b?.refresh();

const result: Record<string, unknown> = { ok: false, then };
const checks: Record<string, boolean> = {};
const unkept = () => words.some((w) => /could not be kept|deleted this phone's files/.test(w));
try {
  await a.open(phone.key, phone.options);
  a.command({ cmd: "full_speed", on: true });
  await until("the phone running", () => guest > RUNS_MS);
  if (deleted) {
    let cleared = false;
    const clear = () => {
      atLog = null;
      clearOpfs();
      cleared = true;
    };
    if (then === "taken") atLog = clear;
    else clear();
    await until("a write to the phone's log", () => cleared);
    await until("its page told", unkept);
    const from = guest;
    await until("the phone going on", () => guest > from + RUNS_MS);
  } else {
    trouble = true;
    const from = saves;
    await until(`${String(SAVES)} saves more`, () => saves >= from + SAVES);
  }
  let zip: File | null = null;
  if (then === "stop") {
    // its files went with its folder: its memory, its cards and its clock from the phone, its name and options from the core
    const given = await a.exportPhone("");
    if (!("blob" in given)) throw new Error("no zip was given");
    zip = new File([given.blob], given.name);
    const files = await unzipped(zip);
    result.export = [...files].map(([name, b]) => `${name} ${String(b.length)}`);
    const text = (name: string) => Buffer.from(files.get(name) ?? []).toString("utf8");
    checks.exported_whole = files.get("media/upp.nor")?.length === statSync(image).size && files.has("media/upp.sim");
    checks.exported_as_it_was =
      /^name = "Cleared"$/m.test(text("phone.toml")) && /^sound = false$/m.test(text("options.toml"));
    checks.exported_no_history = ![...files.keys()].some((f) => /^(snapshots|replays|screenshots|sounds)\//.test(f));
    // said once the page has the zip
    const lacks = "without its snapshots, screenshots, captured sounds and the memory card that was taken out.";
    await until("what is not in it said", () => words.some((w) => w.endsWith(lacks)));
  }
  asked.length = 0;
  if (then === "taken") {
    // the page's take-over (`core/owner.ts`): the phone's lock stolen
    const { locks } = navigator as unknown as {
      locks: { request(name: string, options: object, then: () => void): Promise<unknown> };
    };
    await locks.request(`ngfxe-phone:${phone.folder.replace(/^ngfxe\//, "")}`, { steal: true }, () => undefined);
  } else {
    a.close();
  }
  await until("the phone closed", () => closed);
  checks.asked = asked.length > 0;
  if (deleted) {
    // what is left to close is closed once its file was asked for
    await sleep(1000);
    checks.none_closed = tally.stuck.length === 0;
    checks.told = then === "stop" || words.includes("This phone was taken over in another tab.");
    if (zip !== null) {
      const c = await tab("C");
      const { phones } = await c.refresh();
      checks.gone_from_the_list = phones.length === 0;
      let runs = false;
      c.on("status", (s) => (runs ||= s.guest_ms > 0));
      const { report } = await c.import([{ file: zip, path: zip.name }]);
      const back = (await c.refresh()).phones[0];
      checks.taken_in = report.phones === 1 && back?.name === "Cleared";
      await c.open(back?.key ?? "", phone.options);
      await until("the phone taken in running", () => runs);
      checks.starts_again = true;
      c.dispose();
    }
  } else if (b !== null) {
    checks.every_save_kept = !unkept();
    trouble = false;
    let runs = false;
    b.on("status", (s) => (runs ||= s.guest_ms > 0));
    await b.refresh();
    await b.open(phone.key, phone.options);
    await until("the phone running in the other tab", () => runs);
    checks.starts_elsewhere = true;
  }
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
result.closed_though_deleted = tally.stuck;
result.asked = asked;
result.words = words;
b?.dispose();
finish(result, a);
