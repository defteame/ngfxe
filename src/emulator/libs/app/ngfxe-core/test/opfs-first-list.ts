// SPDX-License-Identifier: MPL-2.0
// The list of the files a new phone came with, asked for while the phone runs for the first time (the page does so by
// itself 15 s after it is made): the web core under Node on the OPFS stand-in (test/opfs.ts), a phone made and started,
// its memory kept, then its files opened. The core works on the phone's own thread, so what it reads whole there the
// phone waits for. It passes when the files are listed and the list is kept in the phone's folder, with the flash image
// read once at most and nothing of the phone's own memory read from storage. Prints one JSON line; exits 0 when it
// passed.
//
//   node opfs-first-list.ts --wasm DIR --image FILE

import type { FilesView } from "../src/generated/protocol.ts";
import { finish, opt, ranAMoment, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-first-list.ts --wasm DIR --image FILE");
  process.exit(2);
}

/** How long a step may take, on any computer, ms. */
const MOST_MS = 120_000;

/** The bytes read of each file through its access handle, read by read. */
let reads: [path: string, bytes: number][] = [];
installOpfs(new Map(), { bytesRead: (path, bytes) => reads.push([path, bytes]) });
const core = await startNodeCore(wasm, { store: "opfs" });
const views: FilesView[] = [];
core.on("files", (v) => views.push(v));
const result: Record<string, unknown> = { ok: false };

/** What `look` finds, as soon as it finds something; undefined where it never does. */
async function found<T>(look: () => T | undefined): Promise<T | undefined> {
  for (const t0 = performance.now(); performance.now() - t0 < MOST_MS;) {
    const v = look();
    if (v !== undefined) return v;
    await new Promise((ok) => setTimeout(ok, 100));
  }
  return undefined;
}

try {
  result.storage = (await core.ready()).storage;
  const { key: from, options } = await runnableImage(core, image);
  const key = await core.makePhone(from, "New", options, "hle");
  const folder = `ngfxe/phones/${key.slice("phone:".length)}`;
  await ranAMoment(core, key, options, true);
  const size = opfsFiles().get(`ngfxe/${from}`)?.length ?? 0;
  const memory = await found(() => {
    const n = opfsFiles().get(`${folder}/media/upp.nor`)?.length;
    return n === size ? n : undefined;
  });

  reads = [];
  core.openFiles(key);
  const list = await found(() => views.find((v) => v.state === "ready" || v.state === "failed"));
  const kept = await found(() => opfsFiles().get(`${folder}/prebuilt.tsv`)?.length);
  const of = (at: string) => reads.filter(([path]) => path.startsWith(at));
  const checks = {
    has_its_own_memory: size > 0 && memory === size,
    listed: list?.state === "ready" && list.prebuilt && list.files.length > 50,
    list_kept: (kept ?? 0) > 0,
    image_read_once_at_most: of(`ngfxe/${from}`).length <= 1,
    own_memory_never_read: of(`${folder}/media/`).length === 0,
  };
  result.checks = checks;
  result.listed = [list?.state, list?.files.length, list?.error];
  result.reads = reads.filter(([, bytes]) => bytes >= 0x10000);
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
