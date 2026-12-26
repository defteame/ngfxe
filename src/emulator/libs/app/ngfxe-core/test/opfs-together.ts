// SPDX-License-Identifier: MPL-2.0
// Pages opened at the same moment, as a browser restores its tabs: web cores under Node, the tabs of one browser
// (test/opfs.ts, test/locks.ts). As it starts, each core tries the storage on a scratch file, and asks that file
// whether files can be moved there. Where the tabs shared one such file, a tab that removed it took it from another at
// the same step: that one went on without the phones, in another storage, or wrote its files in place from then on.
//
// First tab B's browser is slow to answer one step, the opening of its scratch file (`opening`) or the look-up that
// asks about moves (`lookup`), and tab A starts from beginning to end meanwhile. Then TABS tabs start at once (`many`).
// Every tab has to have the file system, and to write a phone's files whole, moved into place. Then a page closed at
// that step leaves its scratch file: a start a moment later leaves it alone, since it may be another tab's, and a start
// an hour later removes it. Last, a browser that opens no handle leaves none, though the file was made. Prints one JSON
// line; exits 0 when it passed.
//
//   node opfs-together.ts --wasm DIR --image FILE

import type { NgfxeCore } from "../src/api.ts";
import { installLocks } from "./locks.ts";
import { finish, opt, runnableImage, startNodeCore } from "./node-core.ts";
import { asTab, installOpfs, type OpfsChange, opfsFiles } from "./opfs.ts";

const wasmArg = opt("--wasm");
const imageArg = opt("--image");
if (!wasmArg || !imageArg) {
  console.error("usage: node opfs-together.ts --wasm DIR --image FILE");
  process.exit(2);
}
const wasm: string = wasmArg;
const image: string = imageArg;

/** How many tabs start at once. */
const TABS = 8;
/** How long a step may take, on any computer, ms. */
const MOST_MS = 60_000;
/** What a core says of its storage where it has the origin's file system. */
const OPFS = "OPFS (synchronous access handles)";

/** A tab that has started: its core, and what it says of its storage. */
interface Tab {
  core: NgfxeCore;
  storage: string;
}

const cores: NgfxeCore[] = [];
/** The changes since the last phone was asked for. */
const changes: { what: OpfsChange; path: string }[] = [];
const changed = (_: string, what: OpfsChange, path: string) => {
  changes.push({ what, path });
};

/** The tab `name`, once its core is ready (each name a module instance of its own). */
async function started(name: string): Promise<Tab> {
  const core = await startNodeCore(wasm, { store: "auto" }, {}, undefined, name);
  cores.push(core);
  const { storage } = await core.ready();
  return { core, storage };
}

/** For each tab, whether it has the file system and a phone it makes there is written whole: moved into place, no file
 *  of it written where it stands. */
async function whole(tabs: Tab[]): Promise<boolean[]> {
  const first = tabs.find((t) => t.storage === OPFS);
  if (first === undefined) return tabs.map(() => false);
  const { key, options } = await runnableImage(first.core, image);
  const out: boolean[] = [];
  for (const { core, storage } of tabs) {
    if (storage !== OPFS) {
      out.push(false);
      continue;
    }
    await core.refresh();
    changes.length = 0;
    const phone = await core.makePhone(key, `Tab ${String(out.length + 1)}`, options, "hle");
    await core.refresh();
    const folder = `ngfxe/phones/${phone.slice("phone:".length)}/`;
    const how = new Set(changes.filter((c) => c.path.startsWith(folder)).map((c) => c.what));
    out.push(how.has("move") && !how.has("write"));
  }
  return out;
}

/** Tab A started from beginning to end while tab B waits for `step` of its own start. */
async function late(step: "opening" | "lookup"): Promise<Tab[]> {
  let a: Promise<Tab> | undefined;
  const meanwhile = (of: string, tab: string) => {
    if (of !== step || tab !== "B" || a !== undefined) return 0;
    asTab("A");
    a = started(`${step}-a`);
    return a;
  };
  installOpfs(new Map(), {
    changed,
    slow: (_, what, tab) => (what === "handle" ? meanwhile("opening", tab) : 0),
    slowLookup: (_, create, tab) => (create ? 0 : meanwhile("lookup", tab)),
  });
  asTab("B");
  const b = await started(`${step}-b`);
  if (a === undefined) throw new Error(`${step}: B's start had no such step`);
  return [await a, b];
}

/** The files there now that `before` had not. */
const since = (before: ReadonlyMap<string, unknown>) => [...opfsFiles().keys()].filter((p) => !before.has(p));

/** Waits until `done`, MOST_MS at most: whether it was. */
async function until(done: () => boolean): Promise<boolean> {
  const t0 = performance.now();
  while (!done()) {
    if (performance.now() - t0 > MOST_MS) return false;
    await new Promise((ok) => setTimeout(ok, 10));
  }
  return true;
}

installLocks();
const result: Record<string, unknown> = { ok: false };
try {
  const seen: Record<string, { storage: string[]; whole: boolean[] }> = {};
  const look = async (name: string, tabs: Tab[]) => {
    seen[name] = { storage: tabs.map((t) => t.storage), whole: await whole(tabs) };
  };
  await look("opening", await late("opening"));
  await look("lookup", await late("lookup"));
  installOpfs(new Map(), { changed });
  await look("many", await Promise.all(Array.from({ length: TABS }, (_, i) => started(`many-${String(i)}`))));

  // a page closed as its scratch file is being opened: the request is never answered, and the file stays
  const kept = opfsFiles();
  installOpfs(kept, { hold: (_, what) => what === "handle" });
  void started("closed").catch(() => undefined);
  await until(() => since(kept).length > 0);
  const left = since(kept);
  const atClose = opfsFiles();
  installOpfs(atClose);
  await started("soon");
  const soon = since(kept);
  installOpfs(atClose, { aged: true });
  await started("later");
  const later = since(kept);

  // a browser that opens no handle: the core goes on in another storage
  let made = 0;
  installOpfs(kept, {
    unreadable: (_, lookup) => !lookup,
    slowLookup: (_, create) => {
      if (create) made += 1;
      return 0;
    },
  });
  const without = (await started("without")).storage;
  const none = await until(() => since(kept).length === 0);

  const checks = {
    every_tab_has_the_file_system: Object.values(seen).every((s) => s.storage.every((x) => x === OPFS)),
    every_tab_writes_whole_files: Object.values(seen).every((s) => s.whole.every(Boolean)),
    a_scratch_file_left_is_one: left.length === 1,
    left_alone_while_it_is_young: soon.join() === left.join(),
    removed_once_it_is_old: later.length === 0,
    none_stays_where_no_handle_opens: made > 0 && without !== OPFS && none,
    nothing_else_goes: [...kept.keys()].every((p) => opfsFiles().has(p)),
  };
  result.checks = checks;
  result.seen = seen;
  result.left = { left, soon, later };
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
const [first, ...others] = cores;
if (first === undefined) throw new Error(`no core started: ${String(result.error)}`);
for (const core of others) core.dispose();
finish(result, first);
