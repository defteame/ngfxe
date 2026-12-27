// SPDX-License-Identifier: MPL-2.0
// A phone's start while another tab has a file of it open: the web core under Node on the OPFS stand-in (test/opfs.ts),
// a phone made from the image, run a moment and stopped. The file is then held by another tab: let go after a moment,
// and the start waits for it and the phone runs; never let go, and the start gives up after its wait and says why, never
// waiting for good. The storage names a held file as Chrome does, or with `--as webkit` as Safari does, whose name for it
// is an error's with other causes too: the same two ends, in the same words. Prints one JSON line; exits 0 when it
// passed.
//
//   node opfs-held.ts --wasm DIR --image FILE [--as webkit]

import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { asTab, installOpfs } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-held.ts --wasm DIR --image FILE [--as webkit]");
  process.exit(2);
}

/** How long the file is held where it is let go again: longer than a young core waits for any file, ms. */
const HELD_MS = 8_000;
/** How long a start waits for a held file (`owner.rs`'s `WAIT_MS`), ms, and the most it takes with all it does besides. */
const WAIT_MS = 30_000;
const MOST_MS = 75_000;

const sleep = (ms: number) => new Promise<void>((ok) => setTimeout(ok, ms));
interface Handle {
  close(): void;
}

installOpfs(new Map(), { webkit: opt("--as") === "webkit" });
asTab("A");
const core = await startNodeCore(wasm, { store: "opfs" }, {}, undefined, "A");
await core.ready();
const result: Record<string, unknown> = { ok: false };
try {
  const phone = await madePhone(core, image, "Held");
  const options = { ...phone.options, sound: false, keep_state: true };
  await ranAMoment(core, phone.key, options, false);

  /** The file of the phone's journal that a start opens first, held by another tab. */
  const hold = async (): Promise<Handle> => {
    asTab("B");
    let dir = await navigator.storage.getDirectory();
    asTab("A");
    for (const part of phone.folder.split("/")) dir = await dir.getDirectoryHandle(part);
    const file = await dir.getFileHandle("die.j0", { create: true });
    return (file as unknown as { createSyncAccessHandle(): Promise<Handle> }).createSyncAccessHandle();
  };
  /** One start: whether the phone runs, how long it took, and what was said. */
  const start = async (): Promise<{ runs: boolean; ms: number; said: string[] }> => {
    const said: string[] = [];
    const off = core.on("state", ({ state }) => {
      if (typeof state === "object" && "refused" in state) said.push(...state.refused);
    });
    const t0 = performance.now();
    const runs = await Promise.race([
      core.open(phone.key, options).then(
        () => true,
        () => false,
      ),
      sleep(MOST_MS).then(() => null),
    ]);
    off();
    if (runs === null) throw new Error(`the start still waits after ${String(MOST_MS)} ms`);
    return { runs, ms: Math.round(performance.now() - t0), said };
  };

  const forGood = await hold();
  const gaveUp = await start();
  forGood.close();
  const aMoment = await hold();
  void sleep(HELD_MS).then(() => {
    aMoment.close();
  });
  const waited = await start();

  const checks = {
    gives_up: !gaveUp.runs && gaveUp.ms >= WAIT_MS && gaveUp.ms < MOST_MS,
    says_why:
      gaveUp.said.length === 1 &&
      gaveUp.said[0] ===
        "This phone's kept state cannot be read now (another tab holds its files): try again in a moment",
    waits: waited.runs && waited.ms >= HELD_MS - 100 && waited.said.length === 0,
  };
  result.checks = checks;
  result.gave_up = gaveUp;
  result.waited = waited;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
