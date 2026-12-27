// SPDX-License-Identifier: MPL-2.0
// The browser deletes the site's files while a phone runs from them, as Chrome does on a full disk or when a person
// clears the site's data: the web core under Node on the OPFS stand-in (test/opfs.ts, `clearOpfs`). The phone goes on
// and its page is told that its state is not kept; then it is stopped (`--then stop`), after an export of it that ends
// in words and gives no zip, or another tab that still lists it takes it over (`--then taken`). No file the browser has deleted is closed: Chrome never comes back from that, and
// the phone would stand still for good.
//
// The core asks for a file before it closes it. Where nothing is deleted and the browser refuses that (`--then
// refused`), or takes two seconds over it (`--then late`), every save of the running phone is kept as ever, and once it
// is stopped its files are closed: another tab starts it. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-cleared.ts --wasm DIR --image FILE [--then stop|taken|refused|late]

import type { NgfxeCore } from "../src/api.ts";
import { installLocks } from "./locks.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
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
const tally = installOpfs(new Map(), {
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
    clearOpfs();
    await until("its page told", unkept);
    const from = guest;
    await until("the phone going on", () => guest > from + RUNS_MS);
  } else {
    trouble = true;
    const from = saves;
    await until(`${String(SAVES)} saves more`, () => saves >= from + SAVES);
  }
  if (then === "stop") {
    // its open files still read, but its record and its options went: no whole phone
    const ended = await a.exportPhone("").then(
      (e) => `saved ${e.name}`,
      (e: unknown) => (e instanceof Error ? e.message : String(e)),
    );
    result.export = ended;
    checks.not_exported =
      ended === "Export: the phone's files are no longer in this browser's storage: nothing exported";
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
