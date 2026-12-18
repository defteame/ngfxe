// SPDX-License-Identifier: MPL-2.0
// The translators' stores in the browser while no session writes or takes one (`ngfxe_app_shell::xlat_store::WRITTEN`,
// `TAKEN`): the web core's LLE module under Node on the OPFS stand-in (test/opfs.ts), handed its build's identity as
// the worker script hands it (the module's SHA-256, `set_build`). Two stores an earlier build wrote are there from the
// start: one for the phone about to be made, one for a phone that is gone. A phone made of a flash image runs a moment
// in LLE mode and closes, twice: it writes no store and takes none (its log says nothing of one). *Storage…* counts
// both stores in the start-up cache, where they lie, and both as leftovers. The phone deleted takes its store with it;
// *Remove leftovers* removes the other; the start-up cache cleared (its row's *Clear*) with none running leaves nothing
// of it. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-store.ts --wasm DIR --image FILE

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { finish, opt, ranAMoment, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-store.ts --wasm DIR --image FILE");
  process.exit(2);
}

// stores an earlier build wrote: one for the phone about to be made ("Store" makes the folder `phones/store`), one for
// a phone that is gone
const mine = "ngfxe/xlat/store+0123456789abcdef+1.store";
const ghost = "ngfxe/xlat/ghost+0123456789abcdef+2.store";
installOpfs(
  new Map([
    [mine, new Uint8Array(4096)],
    [ghost, new Uint8Array(2048)],
  ]),
);
const build = createHash("sha256")
  .update(readFileSync(join(wasm, "ngfxe_web_core_lle_bg.wasm")))
  .digest("hex");
const core = await startNodeCore(wasm, { store: "opfs", dsp: "lle" }, {}, build);
await core.ready();
const row = await runnableImage(core, image);
const options = { ...row.options };
const key = await core.makePhone(row.key, "Store", options, "lle");
const phone = key.slice("phone:".length);
const folder = `ngfxe/phones/${phone}`;
/** The stores in storage now, by path, in order. */
const stores = (): string[] =>
  [...opfsFiles().keys()].filter((p) => p.startsWith("ngfxe/xlat/") && p.endsWith(".store")).sort();
/** Whether `got` holds exactly `want`. */
const exactly = (got: string[], want: string[]) => JSON.stringify(got) === JSON.stringify([...want].sort());

await ranAMoment(core, key, options, false);
const first = stores();
await ranAMoment(core, key, options, false);
const second = stores();
const log = new TextDecoder().decode(opfsFiles().get(`${folder}/session.log`) ?? new Uint8Array());
const said = log.split("\n").filter((l) => l.startsWith("store "));

/** An answer within 30 s, else null. */
const within = <T>(p: Promise<T>): Promise<T | null> =>
  Promise.race([p, new Promise<null>((ok) => setTimeout(() => ok(null), 30000))]);
const stored = await within(core.storage());
// the phone deleted: its store goes with it, whichever build wrote it
core.remove(key);
const deleted = await within(
  (async () => {
    for (let i = 0; i < 100; i++) {
      if (!(await core.refresh()).phones.some((p) => p.key === key)) return true;
      await new Promise((ok) => setTimeout(ok, 200));
    }
    return false;
  })(),
);
const gone = stores();
const cleaned = await within(core.removeLeftovers());
const after = stores();
// cleared with no phone running: nothing of the start-up cache left
const clearedIdle = await within(core.clearCache());
const afterClear = stores();

const cache = stored?.parts.find((p) => p.kind === "dsp")?.bytes ?? 0;
const checks = {
  phone_folder: phone === "store",
  // no store written (`xlat_store::WRITTEN`): the two there from the start alone, after either session
  none_written: exactly(first, [mine, ghost]) && exactly(second, [mine, ghost]),
  // none taken (`xlat_store::TAKEN`): no line of one in the log
  none_taken_at_the_next_opening: said.length === 0,
  counted_where_they_lie: cache >= 4096 + 2048,
  earlier_builds_leftovers: stored !== null && stored.leftovers >= 4096 + 2048 && stored.leftover_files >= 2,
  deleted_with_the_phone: deleted === true && exactly(gone, [ghost]),
  removed_with_the_leftovers: cleaned !== null && after.length === 0,
  cleared_with_none_running:
    clearedIdle !== null &&
    afterClear.length === 0 &&
    (clearedIdle.parts.find((p) => p.kind === "dsp")?.bytes ?? 0) === 0,
};
finish(
  {
    ok: Object.values(checks).every(Boolean),
    checks,
    first,
    second,
    said,
    gone,
    after,
    afterClear,
    cache,
  },
  core,
);
