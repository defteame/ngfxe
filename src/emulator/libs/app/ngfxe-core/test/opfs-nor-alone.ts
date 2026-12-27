// SPDX-License-Identifier: MPL-2.0
// A phone made from one of its two flash memories, the NOR: the web core under Node on the OPFS stand-in (test/opfs.ts),
// whose page says that the Gallery, in the NAND, starts empty. Its first start lays that NAND erased; the phone formats
// it, and it is kept with its NOR. It starts again from what it kept, and from the snapshot of its first session, whose
// start had no NAND. With the kept NAND gone it is refused in plain words, nothing of it changes, and its export ends
// without a file; reset, it starts as it was made. A phone made from both files whose image's NAND is gone before its
// first start is refused as well, and starts once both files are back. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-nor-alone.ts --wasm DIR --image FILE --nand FILE [--family NAME]

import { readFileSync } from "node:fs";
import { basename } from "node:path";

import type { RestartFrom } from "../src/generated/protocol.ts";
import { finish, opt, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const nand = opt("--nand");
const family = opt("--family");
if (!wasm || !image || !nand) {
  console.error("usage: node opfs-nor-alone.ts --wasm DIR --image FILE --nand FILE [--family NAME]");
  process.exit(2);
}

/** How far a first start runs: the phone has formatted its NAND. */
const FORMATTED = 200_000_000;
/** How long one step of the test may take, on any computer, ms. */
const MOST_MS = 300_000;

installOpfs(new Map());
const core = await startNodeCore(wasm, { store: "opfs", dsp: "lle", ...(family ? { family } : {}) });
const result: Record<string, unknown> = { ok: false };

/** Resolves with what `on` gives once it gives something; rejects after `MOST_MS`. */
function once<T>(what: string, on: (ok: (v: T) => void) => () => void): Promise<T> {
  return new Promise((ok, no) => {
    const timer = setTimeout(() => {
      no(new Error(`${what} did not come`));
    }, MOST_MS);
    const off = on((v) => {
      clearTimeout(timer);
      off();
      ok(v);
    });
  });
}

const file = (path: string) => new File([new Uint8Array(readFileSync(path))], basename(path));
/** The file `path` of the storage taken away. */
async function gone(path: string): Promise<void> {
  const parts = path.split("/");
  const name = parts.pop() ?? "";
  let dir = await navigator.storage.getDirectory();
  for (const p of parts) dir = await dir.getDirectoryHandle(p);
  await dir.removeEntry(name);
}
const same = (a: Uint8Array | undefined, b: Uint8Array | undefined) =>
  a !== undefined && b !== undefined && Buffer.compare(a, b) === 0;

try {
  await core.ready();
  const row = await runnableImage(core, image);
  const options = { ...row.options, sound: false, keep_state: true };
  /** The phone's start: "running", or what it is refused with. */
  const start = (key: string, from: RestartFrom = "kept") =>
    core.open(key, options, from).then(
      () => "running",
      (e: unknown) => (e instanceof Error ? e.message : String(e)),
    );
  /** The running phone at full speed until it ran `steps` more. */
  const runs = async (steps: number) => {
    core.command({ cmd: "full_speed", on: true });
    let to = Infinity;
    await once<true>("the phone's steps", (ok) =>
      core.on("status", (s) => {
        if (to === Infinity) to = s.steps + steps;
        if (s.steps >= to) ok(true);
      }),
    );
  };
  const stopped = async () => {
    const closed = once<true>("the phone's stop", (ok) =>
      core.on("state", (e) => {
        if (e.state === "closed") ok(true);
      }),
    );
    core.close();
    await closed;
    await core.refresh();
  };
  const media = (key: string) => {
    const at = `ngfxe/phones/${key.slice("phone:".length)}/media/upp.`;
    const files = opfsFiles((p) => p === `${at}nor` || p === `${at}nand`);
    return { at, nor: files.get(`${at}nor`), nand: files.get(`${at}nand`) };
  };

  // its first start, from the image: the NAND it formats is kept with its NOR
  const key = await core.makePhone(row.key, "Alone", options, "lle");
  const first = await start(key);
  result.first = first;
  if (first !== "running") throw new Error(`its first start: ${first}`);
  await runs(FORMATTED);
  const snapshots = once<string | undefined>("the snapshot", (ok) =>
    core.on("snapshots", (e) => {
      if (e.list.length > 0) ok(e.list[0]?.file);
    }),
  );
  core.command({ cmd: "save_snapshot", name: "First" });
  const snapshot = await snapshots;
  await stopped();
  const kept = media(key);

  // from what it kept, and from the snapshot of its first session
  const again = await start(key);
  if (again === "running") await stopped();
  const back = await start(key, { snapshot: snapshot ?? "" });
  if (back === "running") await stopped();

  // the kept NAND gone: refused, its NOR as it was; reset, it starts as it was made
  const before = media(key);
  await gone(`${before.at}nand`);
  const lost = await start(key);
  if (lost === "running") await stopped();
  const after = media(key);
  const exported = await core.exportPhone(key).then(
    () => "exported",
    (e: unknown) => (e instanceof Error ? e.message : String(e)),
  );
  core.reset(key);
  await core.refresh();
  const reset = await start(key);
  if (reset === "running") await stopped();

  // one made from both files, the image's NAND gone before its first start; then both files again
  await core.import([file(image), file(nand)]);
  const whole = await core.makePhone(row.key, "Whole", options, "lle");
  const beside = [...opfsFiles((p) => /^ngfxe\/images\/.*\.nand$/.test(p)).keys()];
  for (const p of beside) await gone(p);
  const half = await start(whole);
  if (half === "running") await stopped();
  const none = media(whole);
  await core.import([file(image), file(nand)]);
  const both = await start(whole);
  if (both === "running") await stopped();

  Object.assign(result, { again, back, lost, exported, reset, beside, half, both, nand: kept.nand?.length ?? null });
  const plain = (why: string, wayOn: string) =>
    why.includes("its NAND, so it wasn't started and nothing was changed") &&
    why.includes(wayOn) &&
    !/\.(nor|nand)/.test(why);
  const checks = {
    kept: kept.nor !== undefined && kept.nand?.length === readFileSync(nand).length,
    formatted: kept.nand?.some((b) => b !== 0xff) === true,
    again: again === "running",
    from_its_snapshot: back === "running",
    lost_refused: plain(lost, "reset it to its factory state"),
    nothing_changed: same(before.nor, after.nor) && after.nand === undefined,
    lost_not_exported: exported === "Export: a part of the phone's memory is missing, its NAND: nothing exported",
    reset_starts: reset === "running",
    one_beside: beside.length === 1,
    half_refused: plain(half, "Add both files of the image together"),
    nothing_written: none.nor === undefined && none.nand === undefined,
    both_back: both === "running",
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
