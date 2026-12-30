// SPDX-License-Identifier: MPL-2.0
// What a phone taken in to the browser's storage brings, and one that fails half way: the web core under Node on the OPFS
// stand-in (test/opfs.ts). A phone with both links to PC tools on and this computer's camera and microphone in use is made
// of `--image`, run a moment and exported, so that the phone started last has them all on. It is then taken in again as a
// stranger's would be: a zip whose options are spelled another way, and a folder with none. Each time its options must
// be there, with the links off, the camera and the microphone asked for again. Then, with its flash image refused as a full
// storage does, nothing of it may stay, and the next try must take it in. No file is asked for more than a block at once
// (test/large-reads.ts): Safari's engine reads no more than so much of one. Prints one JSON line; exits 0 when it passed.
//
//   node opfs-import.ts --wasm DIR --image FILE

import type { ImportFile } from "../src/api.ts";
import { BLOCK } from "../src/blob-bytes.ts";
import { refuseLargeReads } from "./large-reads.ts";
import { finish, madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-import.ts --wasm DIR --image FILE");
  process.exit(2);
}

const reads = refuseLargeReads();
let refusing = false;
installOpfs(new Map(), { refuse: (path) => refusing && path.endsWith("/media/upp.nor") });
const core = await startNodeCore(wasm, { store: "opfs" });
await core.ready();
const on = { fbus_tcp: "6000", ir_tcp: "6001", link_log: true, camera: "live", mic_file: "live" } as const;
const { key, options, folder } = await madePhone(core, image, "Theirs", on);
await ranAMoment(core, key, options, false);

const inFolder = () => [...opfsFiles()].filter(([p]) => p.startsWith(`${folder}/`));
const exported = await core.exportPhone(key);
if (exported.type !== "download") throw new Error("the web's export is a download");

/** The exported zip with its options' file named in capitals, in its header and in the directory. */
const spelled = Buffer.from(await reads.whole(exported.blob));
let renamed = 0;
for (let at = spelled.indexOf("/options.toml"); at >= 0; at = spelled.indexOf("/options.toml", at + 1)) {
  spelled.write("/OPTIONS.TOML", at, "latin1");
  renamed += 1;
}
const zip: ImportFile[] = [{ file: new File([spelled], "theirs.zip"), path: "theirs.zip" }];
/** The phone's folder as it was kept, without its options. */
const bare: ImportFile[] = inFolder()
  .filter(([p]) => !p.endsWith("/options.toml"))
  .map(([p, b]) => ({ file: new File([b.slice()], "f"), path: p.slice("ngfxe/".length) }));

/** The phone taken away, then `files` imported: what the import says, and the phone's options as its file has them and
 *  as the library lists them. */
async function taken(files: ImportFile[]) {
  if ((await core.refresh()).phones.some((p) => p.key === key)) core.remove(key);
  for (let i = 0; i < 100 && inFolder().length > 0; i++) await new Promise((ok) => setTimeout(ok, 50));
  const { report } = await core.import(files);
  const model = await core.refresh();
  const o = model.options.find(([k]) => k === key)?.[1];
  const text = new TextDecoder().decode(opfsFiles().get(`${folder}/options.toml`));
  return {
    phones: report.phones,
    left_out: report.left_out.length,
    files: inFolder().length,
    options: o && [o.fbus_tcp, o.ir_tcp, o.link_log, o.camera, o.mic_file],
    written: ["fbus_tcp", "ir_tcp", "camera_access", "mic_access"].every((k) => text.includes(`${k} = ""`)),
  };
}
type Taken = Awaited<ReturnType<typeof taken>>;
/** Whether it was taken in with nothing on: its camera and microphone asked for, or a new phone's where it said nothing. */
const settled = (t: Taken) =>
  t.phones === 1 &&
  t.left_out === 0 &&
  t.written &&
  t.options?.slice(0, 3).join() === ",,false" &&
  !t.options.includes("live");

const bySpelling = await taken(zip);
const withNone = await taken(bare);
refusing = true;
const zipRefused = await taken(zip);
const folderRefused = await taken(bare);
refusing = false;
const { report } = await core.import(zip);
const whole = (t: Taken) => t.phones === 0 && t.left_out > 0 && t.files === 0;
finish(
  {
    ok:
      renamed === 2 &&
      spelled.length > BLOCK &&
      reads.refused.length === 0 &&
      bare.length > 3 &&
      settled(bySpelling) &&
      settled(withNone) &&
      whole(zipRefused) &&
      whole(folderRefused) &&
      report.phones === 1,
    renamed,
    zip: spelled.length,
    refused: reads.refused,
    bySpelling,
    withNone,
    zipRefused,
    folderRefused,
    again: report.phones,
  },
  core,
);
