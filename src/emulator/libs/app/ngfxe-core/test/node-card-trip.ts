// SPDX-License-Identifier: MPL-2.0
// A phone instance with its memory card, the card taken out before and a snapshot, as the desktop app exports one, through
// the browser's core under Node on the OPFS stand-in (test/opfs.ts; tests/tests/desktop_core.rs runs it): taken in, its
// phone listed and its folder holding the three files (their SHA-256 printed, for the caller to hold to its own), then
// exported again with its history into `--out`, for the desktop to take back. Prints one JSON line; exits 0 when it
// passed.
//
//   node node-card-trip.ts --wasm DIR --zip FILE --out FILE

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

import { finish, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const zip = opt("--zip");
const out = opt("--out");
if (!wasm || !zip || !out) {
  console.error("usage: node node-card-trip.ts --wasm DIR --zip FILE --out FILE");
  process.exit(2);
}
installOpfs(new Map());
const core = await startNodeCore(wasm, { store: "opfs" });
await core.ready();

/** A file's SHA-256; null where it is not there. */
const sha = (b: Uint8Array | undefined) => (b === undefined ? null : createHash("sha256").update(b).digest("hex"));

const seen: Record<string, unknown> = {};
let ok = false;
try {
  const name = basename(zip);
  const { report } = await core.import([{ file: new File([readFileSync(zip)], name), path: name }]);
  const phone = (await core.refresh()).phones.find((p) => p.key.startsWith("phone:"));
  if (phone === undefined) throw new Error(`no phone taken in: ${JSON.stringify(report)}`);
  const folder = `ngfxe/phones/${phone.key.slice("phone:".length)}`;
  const files = opfsFiles();
  seen.taken_in = {
    phones: report.phones,
    left_out: report.left_out.length,
    card: sha(files.get(`${folder}/media/upp.mmc`)),
    out: sha(files.get(`${folder}/media/upp.mmc.out`)),
    snapshot: sha(files.get(`${folder}/snapshots/snap-1.snap`)),
  };
  const exported = await core.exportPhone(phone.key, { history: true });
  if (exported.type !== "download") throw new Error("the web's export is a download");
  writeFileSync(out, new Uint8Array(await exported.blob.arrayBuffer()));
  seen.exported = exported.name;
  ok = true;
} catch (e) {
  seen.error = e instanceof Error ? e.message : String(e);
}
finish({ ok, ...seen }, core);
