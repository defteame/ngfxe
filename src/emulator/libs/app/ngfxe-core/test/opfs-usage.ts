// SPDX-License-Identifier: MPL-2.0
// The usage Chrome keeps for the origin never drops below zero (Chrome reads that back after a restart as nearly
// 4 GiB): the web core under Node on the OPFS stand-in (test/opfs.ts, which keeps that usage as Chrome does: a write or
// a truncation through an access handle never changes it, a file removed or replaced takes its size off). The core
// takes in a flash image, makes a phone of it, runs it a moment and closes it (its die, journal, clock and log
// written), keeps new options for it (a file replaced), deletes the phone, then deletes the image: every one of those
// files was written through a handle, so each removal or replacement must take nothing off. Then *Storage…*: a
// download's part left over is counted and removed (*Remove leftovers*), and *Clear all data* leaves nothing. Prints
// one JSON line; exits 0 when it passed.
//
//   node opfs-usage.ts --wasm DIR --image FILE

import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { partials } from "../src/images/partials.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-usage.ts --wasm DIR --image FILE");
  process.exit(2);
}

const tally = installOpfs();
const core = await startNodeCore(wasm, { store: "opfs" });
await core.ready();
const steps: { step: string; saved: number; files: string[] }[] = [];
const note = (step: string) => {
  steps.push({ step, saved: tally.saved, files: [...opfsFiles().keys()] });
};
/** The library listed again until `done` holds of it (10 s at most): a removal is answered by the listing after it. */
const until = async (done: (m: Awaited<ReturnType<typeof core.refresh>>) => boolean) => {
  for (let i = 0; i < 50; i++) {
    if (done(await core.refresh())) return;
    await new Promise((ok) => setTimeout(ok, 200));
  }
};

const { key, options, folder } = await madePhone(core, image, "Usage");
note("made");
await ranAMoment(core, key, options, false);
note("ran and closed");
core.remember(key, { ...options, scale: options.scale === 3 ? 4 : 3 });
await core.refresh();
note("options kept again");
core.remove(key);
await until((m) => !m.phones.some((p) => p.key === key));
note("phone deleted");
for (const img of (await core.refresh()).images) {
  core.remove(img.key);
  await until((m) => !m.images.some((i) => i.key === img.key));
}
note("images deleted");
// a download stopped part way and a folder a deleted phone left: *Storage…*'s leftovers, removed; then all cleared
const part = await (await partials()).open("dies/.partial/x.nor.gz.part");
part.write(0, new Uint8Array(1 << 20));
await part.close();
await core.refresh();
/** An answer within 30 s, else null (a core without the command answers nothing). */
const within = <T>(p: Promise<T>): Promise<T | null> =>
  Promise.race([p, new Promise<null>((ok) => setTimeout(() => ok(null), 30000))]);
const stored = await within(core.storage());
const leftovers = await within(core.removeLeftovers());
note("leftovers removed");
const cleared = await within(core.clearData());
note("all cleared");

const left = [...opfsFiles().keys()].filter((p) => p.startsWith(`${folder}/`) || p.startsWith("ngfxe/images/"));
const checks = {
  never_below_zero: steps.every((s) => s.saved >= 0),
  storage_told: stored !== null && stored.leftovers >= 1 << 20 && leftovers?.leftovers === 0,
  all_cleared:
    cleared !== null &&
    cleared.parts.length === 0 &&
    [...opfsFiles().keys()].every((p) => !p.startsWith("ngfxe/phones/")),
  phone_gone: !left.some((p) => p.startsWith(`${folder}/`)),
  images_gone: !left.some((p) => p.startsWith("ngfxe/images/")),
};
finish({ ok: Object.values(checks).every(Boolean), checks, steps, left, stored, cleared }, core);
