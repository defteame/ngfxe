// SPDX-License-Identifier: MPL-2.0
// A whole-file write cut between emptying the old file and moving the new one over it is finished at the next start:
// the web core under Node on the OPFS stand-in (test/opfs.ts). A phone is made, then new options are kept while the
// stand-in never answers the move over `options.toml` (a page closed at that moment): the file is left empty, the new
// bytes whole in the temporary named for it. A new core over that storage (the files a session old) moves the
// temporary over the empty file: the new options, never an empty file. Then the other cuts: a temporary cut off before
// it was whole, and one named for a file never emptied, are removed, and the good file stays as it was. Then a phone
// that starts from a snapshot, its flash memory cut the same way, and a new core over that at once (the temporary is
// too young to be told from another tab's): the memory is the snapshot's, and the clock the one kept with it, never
// the folder's from before. The count the stand-in keeps as Chrome does never drops below zero. Prints one JSON line;
// exits 0 when it passed.
//
//   node opfs-cut.ts --wasm DIR --image FILE

import { madePhone, opt, ranAMoment, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-cut.ts --wasm DIR --image FILE");
  process.exit(2);
}
const text = (b: Uint8Array | undefined) => new TextDecoder().decode(b ?? new Uint8Array(0));
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

// the first session: a phone made, then its options kept while the move over them never comes
let cutting = false;
installOpfs(new Map(), { hold: (path, what) => cutting && what === "move" && path.endsWith("/options.toml") });
const first = await startNodeCore(wasm, { store: "opfs" });
await first.ready();
const { key, options, folder } = await madePhone(first, image, "Cut");
const file = `${folder}/options.toml`;
const old = text(opfsFiles().get(file));
cutting = true;
const scale = options.scale === 3 ? 4 : 3;
first.remember(key, { ...options, scale });
// the file emptied and the move asked for, never answered
for (let i = 0; i < 100 && (opfsFiles().get(file)?.length ?? 1) !== 0; i++) await sleep(50);
const atCut = opfsFiles();
const bound = [...atCut.keys()].filter((p) => p.startsWith("ngfxe/.writing/"));
first.dispose();

// the next start, over what the browser kept
const tally = installOpfs(atCut, { aged: true });
const second = await startNodeCore(wasm, { store: "opfs" });
await second.ready();
const restored = text(opfsFiles().get(file));
const leftAfter = [...opfsFiles().keys()].filter((p) => p.startsWith("ngfxe/.writing/"));
second.dispose();

// the other cuts: a temporary cut off before it was whole, and one named for a good file never emptied
const good = new Map(opfsFiles());
good.set(file, new TextEncoder().encode(old));
good.set("ngfxe/.writing/zz-9", new TextEncoder().encode("# ngfxe: the options this ph"));
good.set(
  `ngfxe/.writing/zz-10~${file.slice("ngfxe/".length).replaceAll("/", "%2F")}`,
  new TextEncoder().encode("# ngfxe: other options, whole"),
);
const tally2 = installOpfs(good, { aged: true });
const third = await startNodeCore(wasm, { store: "opfs" });
await third.ready();
const kept = text(opfsFiles().get(file));
const leftThird = [...opfsFiles().keys()].filter((p) => p.startsWith("ngfxe/.writing/"));
third.dispose();

// a phone started from a snapshot after it ran on, the move over its memory never answered
let starting = false;
const DIE = "/media/upp.nor";
installOpfs(new Map(), { hold: (path, what) => starting && what === "move" && path.endsWith(DIE) });
const fourth = await startNodeCore(wasm, { store: "opfs" });
await fourth.ready();
const phone = await madePhone(fourth, image, "Put back");
await ranAMoment(fourth, phone.key, phone.options, true);
let snapshot = "";
fourth.on("snapshots", (e) => (snapshot = e.list.find((s) => s.name === "Moment")?.file ?? snapshot));
fourth.command({ cmd: "save_snapshot", name: "Moment" });
for (let i = 0; i < 400 && snapshot === ""; i++) await sleep(50);
const closed = new Promise<void>((ok) => {
  fourth.on("state", (e) => {
    if (e.state === "closed") ok();
  });
});
await sleep(1500);
fourth.close();
await Promise.race([closed, sleep(30_000)]);
await fourth.refresh();
const [die, clock] = [`${phone.folder}${DIE}`, `${phone.folder}/rtc.txt`];
const before = opfsFiles();
starting = true;
const playing = { ...phone.options, sound: false, keep_state: true };
fourth.open(phone.key, playing, { snapshot }).catch(() => undefined);
for (let i = 0; i < 400 && (opfsFiles().get(die)?.length ?? 1) !== 0; i++) await sleep(50);
const torn = opfsFiles();
fourth.dispose();
const whole = [...torn].find(([p]) => p.startsWith("ngfxe/.writing/") && p.endsWith("%2Fmedia%2Fupp.nor"))?.[1];
const records = ["die.j0", "die.j1"].map((n) => Buffer.from(torn.get(`${phone.folder}/${n}`) ?? []));

// the page opened again within the minute
installOpfs(torn);
const fifth = await startNodeCore(wasm, { store: "opfs" });
await fifth.ready();
await fifth.refresh();
const after = opfsFiles();
fifth.dispose();
const same = (a: Uint8Array | undefined, b: Uint8Array | undefined) =>
  a !== undefined && b !== undefined && Buffer.compare(a, b) === 0;
const clockAfter = Buffer.from(after.get(clock) ?? []);

const checks = {
  memory_left_empty: snapshot !== "" && torn.get(die)?.length === 0 && (whole?.length ?? 0) > 0,
  memory_the_snapshots: same(after.get(die), whole) && !same(after.get(die), before.get(die)),
  clock_kept_with_it: clockAfter.length > 0 && records.some((r) => r.includes(clockAfter)),
  clock_not_from_before: !same(clockAfter, before.get(clock)),
  cut_leaves_it_empty: atCut.get(file)?.length === 0 && bound.some((p) => p.includes("~")),
  restored_whole: restored.length > 0 && restored.includes(`scale = ${String(scale)}`),
  no_temporary_left: leftAfter.length === 0,
  good_file_kept: kept === old,
  cut_off_temporaries_removed: leftThird.length === 0,
  never_below_zero: tally.saved >= 0 && tally2.saved >= 0,
};
process.stdout.write(
  `${JSON.stringify({ ok: Object.values(checks).every(Boolean), checks, bound, restored: restored.slice(0, 200), leftAfter, leftThird })}\n`,
);
process.exit(Object.values(checks).every(Boolean) ? 0 : 1);
