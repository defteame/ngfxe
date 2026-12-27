// SPDX-License-Identifier: MPL-2.0
// A snapshot the person saves is said saved only once its file is kept, and the list that follows has it: the web core
// under Node on the OPFS stand-in (test/opfs.ts), a phone made from the image and running, then *Save snapshot* with a
// name. Its file goes to the page at once (a download) either way. Prints one JSON line; exits 0 when it passed.
//
// `--case slow`: the storage answers the move of the snapshot's file into the phone's `snapshots/` only after 6 s
// (longer than a listing waits for a keeper that writes nothing). "Snapshot saved" comes once the file is there, never
// before, and the snapshots list that follows names it.
// `--case merged`: the phone at full speed, the session log's access handle answered after 300 ms (so its lines and
// the replay's records queue up behind the snapshot while the keeper writes) and the snapshot's move after 1.5 s. The
// appends given after the save are merged into jobs given before it; the list still waits for the snapshot, and names
// it.
// `--case refused`: the storage refuses that move (`QuotaExceededError`, a full storage). "The snapshot went only
// to your downloads" is said, never "Snapshot saved"; the list that follows has no such snapshot, and no temporary is
// left.
// `--case early`: asked for while the phone still opens (the storage answers the move of its record, which its start
// writes, after 1.5 s). It is saved once the phone is open, under the name it was given.
//
//   node opfs-snapshot.ts --wasm DIR --image FILE --case slow|merged|refused|early

import type { Notice } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
const which = opt("--case") ?? "";
if (!wasm || !image || !["slow", "merged", "refused", "early"].includes(which)) {
  console.error("usage: node opfs-snapshot.ts --wasm DIR --image FILE --case slow|merged|refused|early");
  process.exit(2);
}

const t0 = performance.now();
const at = () => Math.round(performance.now() - t0);
/** A move of a snapshot's file into a phone's `snapshots/` (its name file is not one). */
const snapshotMove = (path: string) => /\/snapshots\/[^/]+\.snap$/.test(path);
/** How long the snapshot's move (`slow`, `merged`), or that of the record of the phone that opens (`early`), waits for its
 *  answer, ms. */
const LATE_MS = which === "slow" ? 6000 : 1500;
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const snapFiles = () => [...opfsFiles().keys()].filter((p) => /\/snapshots\/[^/]+\.snap$/.test(p));

let saving = false;
/** `early`: the phone opens, and when its record's move was held back. */
let opening = false;
const held: { ms: number | null } = { ms: null };
const tally = installOpfs(new Map(), {
  refuse: (path, bytes) => saving && which === "refused" && bytes === undefined && snapshotMove(path),
  slow: (path, what) => {
    if (opening && what === "move" && path.endsWith("/phone.toml")) {
      held.ms = at();
      return LATE_MS;
    }
    if (!saving || which === "refused") return 0;
    if (what === "move" && snapshotMove(path)) return LATE_MS;
    return which === "merged" && what === "handle" && path.endsWith("/session.log") ? 300 : 0;
  },
});
const core = await startNodeCore(wasm, { store: "opfs" });
/** What the core said, in order, with when (ms from the save) and, for "Snapshot saved", whether the file was there. */
const said: { ms: number; error: boolean; text: string; kept?: boolean }[] = [];
const lists: { ms: number; names: string[]; files: string[] }[] = [];
/** When the snapshot's file reached the page (ms from the save). */
const download: { ms: number | null } = { ms: null };
let saveAt = 0;
core.on("notice", (n: Notice) => {
  if (saveAt === 0) return;
  const kept = n.text.startsWith("Snapshot saved") ? snapFiles().length > 0 : undefined;
  said.push({ ms: at() - saveAt, error: n.error, text: n.text, ...(kept === undefined ? {} : { kept }) });
});
core.on("snapshots", (e) => {
  if (saveAt === 0) return;
  lists.push({ ms: at() - saveAt, names: e.list.map((s) => s.name), files: e.list.map((s) => s.file) });
});
core.on("download", (d) => {
  if (saveAt !== 0 && download.ms === null && d.name.endsWith(".snap")) download.ms = at() - saveAt;
});
try {
  await core.ready();
  const { key, options } = await madePhone(core, image, "Snapshots kept", { sound: false });
  opening = which === "early";
  await core.open(key, { ...options, sound: false, keep_state: true });
  if (which === "merged") core.command({ cmd: "full_speed", on: true });
  if (which === "early") for (let i = 0; i < 1000 && held.ms === null; i++) await sleep(1);
  else await sleep(1000);
  saving = true;
  saveAt = at();
  core.command({ cmd: "save_snapshot", name: "Moment" });
  // the list that names it (slow), or the list after the refusal is said (refused): 20 s at most
  const done = () =>
    which !== "refused"
      ? lists.some((l) => l.names.includes("Moment"))
      : said.some((n) => n.error) && lists.some((l) => l.ms >= (said.find((n) => n.error)?.ms ?? Infinity));
  for (let i = 0; i < 200 && !done(); i++) await sleep(100);
  // a late notice or list, given time to come
  await sleep(1000);
  const savedSaid = said.filter((n) => n.text.startsWith("Snapshot saved"));
  const downloadsOnly = said.filter((n) => n.error && n.text.startsWith("The snapshot went only to your downloads: "));
  const lastList = lists.at(-1);
  const first = savedSaid.at(0);
  const checks: Record<string, boolean> =
    which === "early"
      ? {
          // asked for while the phone opened: its record was still on its way
          asked_while_opening: held.ms !== null && saveAt - held.ms < LATE_MS,
          saved_once_open: savedSaid.length === 1 && first?.kept === true,
          listed: lists.some((l) => l.names.includes("Moment")),
          last_list_has_it: lastList?.names.includes("Moment") === true,
          one_file: snapFiles().length === 1,
          nothing_refused: said.every((n) => !n.error),
        }
      : which !== "refused"
        ? {
            // the file handed to the page at once, while the storage takes its time
            download_at_once: download.ms !== null && download.ms < LATE_MS,
            // said once, and only with the file there (not before the storage answered)
            said_once_kept: savedSaid.length === 1 && first?.kept === true && first.ms >= LATE_MS,
            // the list after it names it
            listed: lists.some((l) => l.names.includes("Moment") && l.ms >= (first?.ms ?? Infinity)),
            // no list left standing without it
            last_list_has_it: lastList?.names.includes("Moment") === true,
            nothing_refused: said.every((n) => !n.error),
          }
        : {
            download_at_once: download.ms !== null && download.ms < 5000,
            refused: tally.writesRefused.some((p) => snapshotMove(p)),
            // said to be in the downloads alone, once; never said saved
            said_downloads_only: downloadsOnly.length === 1,
            never_said_saved: savedSaid.length === 0,
            // the list that follows has no snapshot, and no file or temporary of it is left
            listed_without_it: lastList?.files.length === 0,
            no_file_left:
              snapFiles().length === 0 && ![...opfsFiles().keys()].some((p) => p.startsWith("ngfxe/.writing/")),
          };
  finish(
    {
      case: which,
      said,
      lists,
      downloaded: download.ms,
      refused: tally.writesRefused,
      checks,
      ok: Object.values(checks).every(Boolean),
    },
    core,
  );
} catch (e) {
  finish({ case: which, error: String(e instanceof Error ? (e.stack ?? e.message) : e), said, lists, ok: false }, core);
}
