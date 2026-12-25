// SPDX-License-Identifier: MPL-2.0
// A memory card's files changed in the browser's core, under Node (tests/tests/web_core.rs runs it): the TIKU family's
// module holds a phone made of `--die` (the 6230's) on the OPFS stand-in (test/opfs.ts), a new 32 MB card put in. Files
// go onto the card into a folder, one beside a file of its name numbered, and with no folder named each where its kind
// does, the core saying where; one is deleted, a folder is made, and one is deleted with all in it: each change made by a
// files worker of the page's on the card's file the core read, and put back by the core. *Phone content* lists the card as it
// then is, each file's bytes and time as given. Too much for the card is turned down before a file is read, and a file no
// longer there is turned down, the card's file as it was. Prints one JSON line; exits 0 when it passed.
//
//   node node-card.ts --wasm DIR --die FILE

import { createHash } from "node:crypto";

import type { FilesView, PhoneFolder } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const die = opt("--die");
if (!wasm || !die) {
  console.error("usage: node node-card.ts --wasm DIR --die FILE");
  process.exit(2);
}
installOpfs(new Map());
const core = await startNodeCore(wasm, { store: "opfs", family: "tiku" });
await core.ready();
const views: FilesView[] = [];
core.on("files", (v) => views.push(v));
const checks: Record<string, boolean> = {};
const seen: Record<string, unknown> = {};

/** The first listing after the `after`th that is there, or failed. */
async function listed(after: number): Promise<FilesView> {
  for (let i = 0; i < 1200; i++) {
    const v = views.slice(after).find((x) => x.state === "ready" || x.state === "failed");
    if (v) return v;
    await new Promise((ok) => setTimeout(ok, 50));
  }
  throw new Error(`no listing: ${JSON.stringify(views.map((v) => v.state))}`);
}

/** The card's files a listing holds, each by its path from the card's top. */
const onCard = (v: FilesView) =>
  v.files.flatMap((f) => (f.held?.card === true ? [[...f.held.folder, f.name ?? ""].join("/")] : [])).sort();

/** The card's file in storage, by its SHA-256. */
const cardSum = (folder: string) =>
  createHash("sha256")
    .update(opfsFiles().get(`${folder}/media/upp.mmc`) ?? new Uint8Array())
    .digest("hex");

/** Why `p` was turned down; empty where it was not. */
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
    return "";
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
}

const music: PhoneFolder = {
  folder: ["Memory card", "Music files"],
  held: { path: ["Music files"], words: "Memory card › Music files", card: true },
};
const tune = Uint8Array.from({ length: 300_000 }, (_, n) => (n * 7) % 251);
// an MP3's tag at its start: a file's bytes say what it is, whatever its name
tune.set(new TextEncoder().encode("ID3"));
// an even second: a card keeps a file's time to two seconds
const when = new Date(2005, 0, 2, 3, 4, 6).getTime();
try {
  const p = await madePhone(core, die, "Card");
  const made = await core.makeCard({ from: "empty", mb: 32 });
  if (made === null) throw new Error("no card made");
  await core.insertCard(p.key, made);
  const song = new File([tune], "Song.mp3", { lastModified: when });
  await core.cardAdd(p.key, music, [song]);
  seen.put = await core.cardAdd(p.key, music, [song]);
  checks.says_where = JSON.stringify(seen.put) === '["Music files/Song (2).mp3"]';
  core.openFiles(p.key);
  const first = await listed(0);
  seen.first = { card: first.card, files: onCard(first) };
  checks.both_on_the_card = JSON.stringify(onCard(first)) === '["Music files/Song (2).mp3","Music files/Song.mp3"]';
  checks.card_says_how_full =
    first.card !== undefined && first.card.used >= tune.length * 2 && first.card.size > 32_000_000;
  const old = first.files.find((f) => f.name === "Song.mp3" && f.held?.card === true);
  if (old === undefined) throw new Error("no Song.mp3 on the card");
  const bytes = new Uint8Array(await (await core.fileBytes(p.key, old.id)).arrayBuffer());
  checks.its_bytes = Buffer.from(bytes).equals(Buffer.from(tune));
  checks.its_time = old.time === "2005-01-02T03:04:06";
  seen.time = old.time;
  // deleted as a card reader deletes it
  const n = views.length;
  await core.cardDelete(p.key, [old]);
  // the listing as the card now is: one read before the card's change may still come in between
  const left = '["Music files/Song (2).mp3"]';
  await listed(n);
  for (
    let i = 0;
    i < 600 && !views.slice(n).some((v) => v.state === "ready" && JSON.stringify(onCard(v)) === left);
    i++
  )
    await new Promise((ok) => setTimeout(ok, 50));
  const after =
    views
      .slice(n)
      .filter((v) => v.state === "ready")
      .at(-1) ?? (await listed(n));
  seen.after = onCard(after);
  checks.deleted = JSON.stringify(onCard(after)) === left;
  // with no folder named each goes where its kind does
  const suite = new File([new Uint8Array([80, 75, 3, 4])], "Game.jar", { lastModified: when });
  seen.own = await core.cardAdd(p.key, null, [song, suite]);
  checks.each_its_own = JSON.stringify(seen.own) === '["Sounds/Song.mp3","Game.jar"]';
  // a folder made in another, and that one deleted with all in it
  await core.cardFolder(p.key, music, "New ones");
  const folders = (v: FilesView | undefined) =>
    JSON.stringify((v?.folders ?? []).filter((f) => f.held.card === true).map((f) => f.held.path.join("/")));
  const last = async (want: string) => {
    for (let i = 0; i < 600 && folders(views.at(-1)) !== want; i++) await new Promise((ok) => setTimeout(ok, 50));
    return folders(views.at(-1));
  };
  const with_new = '["","Music files","Music files/New ones","Sounds"]';
  seen.made = await last(with_new);
  checks.folder_made = seen.made === with_new;
  await core.cardDelete(p.key, [], [music]);
  seen.left = await last('["","Sounds"]');
  checks.folder_deleted =
    seen.left === '["","Sounds"]' && JSON.stringify(onCard(views.at(-1) ?? after)) === '["Game.jar","Sounds/Song.mp3"]';
  // turned down, the card's file as it was
  const kept = cardSum(p.folder);
  const film = new File([new Uint8Array(40_000_000)], "Film.3gp");
  const big = await refusal(core.cardAdd(p.key, music, [film]));
  seen.big = big;
  checks.too_much_said = /^Memory card: the files need 40\.1 MB and the memory card has \d+\.\d MB free\.$/.test(big);
  const gone = await refusal(core.cardDelete(p.key, [old]));
  seen.gone = gone;
  checks.gone_said = gone === "Memory card: a file to delete is no longer on the memory card.";
  checks.card_as_it_was = cardSum(p.folder) === kept;
} catch (e) {
  seen.error = e instanceof Error ? e.message : String(e);
}
finish({ ok: Object.keys(checks).length === 12 && Object.values(checks).every(Boolean), checks, seen }, core);
