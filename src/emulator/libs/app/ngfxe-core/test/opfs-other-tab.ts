// SPDX-License-Identifier: MPL-2.0
// What a tab lists of a phone that runs in another tab: two web cores under Node, two tabs of one browser (test/opfs.ts,
// test/locks.ts). Tab A runs a new phone for the first time, its state kept in the journal of the phone's folder with
// what its SIM card holds; the card's own file is written as the phone stops. Tab B opens the phone's files meanwhile.
//
// It passes when B's files worker is given the card as A last kept it, and, once A's phone has stopped, the card of its
// file; and when no file, the flash image A holds among them, was asked for more than a block at once
// (test/large-reads.ts). Prints one JSON line; exits 0 when it passed.
//
//   node opfs-other-tab.ts --wasm DIR --image FILE

import { join } from "node:path";
import { pathToFileURL } from "node:url";

import type { NgfxeCore } from "../src/api.ts";
import type { FilesView } from "../src/generated/protocol.ts";
import { refuseLargeReads } from "./large-reads.ts";
import { installLocks } from "./locks.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { asTab, installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-other-tab.ts --wasm DIR --image FILE");
  process.exit(2);
}

/** How long a step may take, on any computer, ms. */
const MOST_MS = 120_000;

/** What `look` finds, as soon as it finds something. */
async function found<T>(what: string, look: () => T | undefined): Promise<T> {
  const t0 = performance.now();
  while (performance.now() - t0 < MOST_MS) {
    const v = look();
    if (v !== undefined) return v;
    await new Promise((ok) => setTimeout(ok, 50));
  }
  throw new Error(`${what}: not in ${MOST_MS} ms`);
}

/** The cards B's files worker was given, by the module of the tab's that ./node-core.ts loads for it. */
const cards: Buffer[] = [];
const { PhoneFiles } = (await import(`${pathToFileURL(join(wasm, "ngfxe_web_files.js")).href}?tab=B`)) as {
  PhoneFiles: { prototype: { sim: (this: unknown, file: Uint8Array) => void } };
};
const { sim } = PhoneFiles.prototype;
PhoneFiles.prototype.sim = function (file) {
  cards.push(Buffer.from(file));
  sim.call(this, file);
};

const reads = refuseLargeReads();
installLocks();
installOpfs(new Map());
const tabs: NgfxeCore[] = [];
const result: Record<string, unknown> = { ok: false };
try {
  for (const name of ["A", "B"]) {
    asTab(name);
    const core = await startNodeCore(wasm, { store: "opfs" }, {}, undefined, name);
    tabs.push(core);
    await core.ready();
  }
  const [a, b] = tabs;
  if (a === undefined || b === undefined) throw new Error("no two tabs");
  const views: FilesView[] = [];
  b.on("files", (v) => views.push(v));
  /** The listing B is given next, and the card with it. */
  const listed = async (key: string): Promise<[FilesView, Buffer | undefined]> => {
    views.length = 0;
    cards.length = 0;
    b.openFiles(key);
    const v = await found("a listing", () => views.find((x) => x.state === "ready" || x.state === "failed"));
    b.closeFiles(key);
    return [v, cards.at(-1)];
  };

  const phone = await madePhone(a, image, "In another tab");
  const own = (name: string) => opfsFiles().get(`${phone.folder}/${name}`);
  await ranAMoment(a, phone.key, phone.options, true);
  const journal = ["die.j0", "die.j1"];
  await found("a state in the journal", () => journal.some((f) => (own(f)?.length ?? 0) > 0) || undefined);
  await b.refresh();
  const [running, card] = await listed(phone.key);
  const before = own("media/upp.sim")?.length ?? null;

  let closed = false;
  a.on("state", ({ state }) => (closed ||= state === "closed"));
  a.close();
  await found("the phone stopped", () => closed || undefined);
  await b.refresh();
  const [stopped, last] = await listed(phone.key);
  const file = Buffer.from(own("media/upp.sim") ?? []);

  const checks = {
    read_from_the_other_tabs_phone: running.state === "ready" && running.source === "other_tab",
    its_file_is_not_written_yet: before === null,
    the_card_is_given: (card?.length ?? 0) > 0 && card?.length === file.length,
    a_block_at_a_time: reads.refused.length === 0,
    then_the_files_own: stopped.state === "ready" && stopped.source === "kept" && last?.equals(file) === true,
  };
  result.checks = checks;
  result.refused = reads.refused;
  result.cards = [card?.length, before, last?.length, file.length];
  result.views = [running, stopped].map((v) => [v.state, v.source, v.files.length, v.error]);
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
const [first, ...others] = tabs;
if (first === undefined) throw new Error(`no core started: ${String(result.error)}`);
for (const core of others) core.dispose();
finish(result, first);
