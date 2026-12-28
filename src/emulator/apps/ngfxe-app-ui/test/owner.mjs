// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scenes of a phone's single owner and its refused kept state: two pages on one phone (the second's Start
// asks, *Take it over here* stops the first, which then writes nothing; a closed tab lets the second start; two pages
// opened at once run it once); and the origin's quota refusing the kept state's writes (the DevTools'
// `Storage.overrideQuotaForOrigin`) while the phone runs and before it starts; and the memory card of a phone another
// page runs, which stays as it is. The pages, the die's phone and the downloads are the harness's (`h`); the driving is
// drive.mjs's.
import { createHash } from "node:crypto";
import { copyFileSync, readFileSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  altShift,
  answerStop,
  askStop,
  click,
  clickSettled,
  exportCard,
  KEYS,
  menuSection,
  phoneMenu,
  powerOn,
  pressTaken,
  showPhone,
  startTaken,
  state,
  stop,
  stopDialog,
  zipNames,
} from "./drive.mjs";
import { committedIn, zipEntry } from "./kept.mjs";
import {
  hearsLate,
  heldList,
  holdList,
  loggedWrites,
  logWrites,
  startHeld,
  startHolds,
  stillAt,
  writesOnceTaken,
} from "./writes.mjs";

/** How long a running phone goes between two writes of its state (the driver's `PERSIST_EVERY_US`), ms. */
const WRITES_EVERY_MS = 10_000;

/** Every notice the core gives the page, kept as it comes (a preloaded script: each `notice` event of the core's
 *  worker, shown as the page's notice or as a toast). */
export const TOASTS = `(() => {
  const said = [];
  window.__said = () => said.slice();
  const W = window.Worker;
  window.Worker = class extends W {
    constructor(...a) {
      super(...a);
      this.addEventListener("message", (m) => {
        const e = m.data?.event;
        if (e?.type === "notice") said.push(String(e.text ?? ""));
      });
    }
  };
})();`;

/** The notices a page was given. */
export const toasts = (p) => p.eval("window.__said ? window.__said() : []");

/** How long one read of `zipWait`'s failure words waits for the page, ms. */
const FACT_MS = 5000;

/** The menu's items as the page shows them: each one's words. */
const MENU_ITEMS = `[...document.querySelectorAll('[role="menuitem"]')].map((m) => m.textContent)`;

/** The file of the next `.zip` download (`dl.wait`). A wait that ends without one says, after its own words (the
 *  downloads the browser began: `begun:`), what the page had then: its notices (`toasts`), its menu's items, its errors
 *  (`errors`) and its last state, so a zip the page never asked for is told from one the harness missed. Each read
 *  waits `factMs` at most; a passing wait reads none. */
export async function zipWait(p, dl, errors, { factMs = FACT_MS } = {}) {
  try {
    return await dl.wait(".zip");
  } catch (e) {
    const read = async (f) => {
      let timer;
      try {
        return await Promise.race([
          f(),
          new Promise((ok) => {
            timer = setTimeout(ok, factMs, `no answer in ${String(factMs)} ms`);
          }),
        ]);
      } catch (x) {
        return `not read: ${String(x?.message ?? x)}`;
      } finally {
        clearTimeout(timer);
      }
    };
    const said = await read(() => toasts(p));
    const menu = await read(() => p.eval(MENU_ITEMS));
    const last = await read(() => state(p));
    throw new Error(
      `${String(e?.message ?? e)}; toasts ${JSON.stringify(said)}; menu ${JSON.stringify(menu)}; errors ${JSON.stringify(errors)}; state ${String(JSON.stringify(last)).slice(0, 1500)}`,
      { cause: e },
    );
  }
}

/** `wait`, its failure reported with what the page showed and its phone's counters. */
async function told(p, wait) {
  try {
    return await wait;
  } catch (e) {
    const s = await state(p).catch(() => null);
    const said = await toasts(p).catch(() => []);
    throw new Error(
      `${String(e.message ?? e)}; toasts ${JSON.stringify(said)}; phone ${JSON.stringify(s?.phone?.state ?? null)}; stats ${JSON.stringify({ persists: s?.core?.stats?.persists, blocks: s?.core?.stats?.blocks })}`,
      { cause: e },
    );
  }
}

/** One look at the folder before B's first commit: `before` and `after` are B's commit counter either side of the read,
 *  `same` whether the folder is as B left it. A sample only where the counter read 0 both sides (a look across B's
 *  first commit is neither A's write nor a pass); null once the counter moved. */
export function steadySample(before, after, same) {
  return before >= 1 || after >= 1 ? null : same;
}

/** How many looks the steady stretch needs for its verdict: a run counts 17 to 20 in either store (a look every 500 ms
 *  until B's first commit), so 5 is well under that and well over none. Fewer means B committed too soon after its
 *  start to show anything of A. */
export const STEADY_FLOOR = 5;

/** The steady stretch's verdict over its counted `samples`: A wrote nothing (every look found the folder as B left it,
 *  over `floor` looks at least); else why not, in words. */
export function steadyVerdict(samples, floor = STEADY_FLOOR) {
  const changed = samples.filter((x) => !x).length;
  if (changed > 0)
    return { ok: false, words: `${changed} of ${samples.length} looks found the folder changed: A wrote` };
  if (samples.length < floor) {
    return {
      ok: false,
      words: `only ${samples.length} looks before B's first commit, ${floor} at least: nothing shown`,
    };
  }
  return { ok: true, words: `${samples.length} looks, the folder as B left it` };
}

/** How many changed looks a failing run reports (`changedLook`): the first few say which files moved, when, and what A
 *  saw of itself then; more repeat it. */
export const CHANGES_SHOWN = 3;

/** Which files of a phone folder differ between two readings (each file's reading by path: size and time, or size and
 *  SHA-256; `null` where none): every file either reading names, so one made or removed since B's start is named too,
 *  each with its reading at B's start (`at_b`) and at the look (`now`). Readings alike name none. */
export function folderChanges(atB, now) {
  const changed = {};
  for (const path of [...new Set([...Object.keys(atB), ...Object.keys(now)])].sort()) {
    const [x, y] = [atB[path] ?? null, now[path] ?? null];
    if (JSON.stringify(x) !== JSON.stringify(y)) changed[path] = { at_b: x, now: y };
  }
  return changed;
}

/** One changed look, as a failing run reports it: its number, the time since *Take it over here* (`ms`), B's commit
 *  counter, the files changed since B's start (`folderChanges`), and `a`: whether A was told, whether its phone was
 *  still open, and its state. */
export function changedLook({ look, ms, commits, atB, now, a }) {
  return { look, ms_after_take_over: ms, b_commits: commits, changed: folderChanges(atB, now), a };
}

/** What a take-over's result says of its changed looks: nothing where there were none (a passing run's result
 *  unchanged), else the looks, `steady_changes`. */
export function changesShown(looks) {
  return looks.length > 0 ? { steady_changes: looks } : {};
}

/** How many of `texts` hold `part`. */
const count = (texts, part) => texts.filter((t) => t.includes(part)).length;

/** What a person is told of a phone's single tab and its kept state, word for word: every such notice and the dialog's
 *  words are these and nothing else. */
const WORDS = [
  /^This phone was taken over in another tab\.$/,
  /^This phone is open in another tab: take it over in All phones, or close it there\.$/,
  /^The phone's state could not be kept \(.+\)\. Save a snapshot to keep this moment\.$/,
  /^The phone's state is kept again\.$/,
  /^The browser deleted this phone's files\. (Export the phone now to keep it, without its snapshots, screenshots and captured sounds|It is gone)\.$/,
  /^The phone's last changes could not be kept \(.+\)\. It starts again as it was kept before them\.$/,
  /^This phone's state can't be kept here \(.+\): it runs, but nothing it does will be kept\. Save a snapshot to keep a moment: it comes as a download\.$/,
  /^This phone's state is kept from now on\.$/,
  /^This phone is open in another tab now\. Change its options there\.$/,
  /^Another tab is still writing this phone's files\. It starts here once they are written\.$/,
  /^Another tab is still writing this phone's files: try again in a moment, or close that tab\.$/,
];

/** Whether every notice of `texts` about a phone's tab or its kept state is one of [`WORDS`]. */
const plain = (texts) =>
  texts.filter((t) => /kept|another tab/i.test(t)).every((t) => WORDS.some((w) => w.test(t))) && !texts.some(raw);

/** Whether a notice shows a file's path or a browser's own error. */
const raw = (t) => /NOT written|Failed to execute|AccessHandle|phones\/|\.(txt|log|sim|nor|toml)\b/.test(t);

/** The take-over dialog's words: its title and its line, word for word. */
const DIALOG = [
  "This phone is open in another tab",
  "Taking it over stops it in the other tab. If that tab is closing, the phone starts here on its own.",
];

const sha256 = (b) => createHash("sha256").update(b).digest("hex");

/** The kept files of a phone folder as the page reads them from the origin's storage (no handle asked): each one's
 *  size and time, `null` where there is none. */
function files(p, folder) {
  return p.eval(`(async () => {
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    const out = {};
    for (const path of ["media/upp.nor", "die.j0", "die.j1", "rtc.txt"]) {
      try {
        let d = root;
        const parts = (${JSON.stringify(folder)} + "/" + path).split("/");
        for (const x of parts.slice(0, -1)) d = await d.getDirectoryHandle(x);
        const f = await (await d.getFileHandle(parts.at(-1))).getFile();
        out[path] = { size: f.size, at: f.lastModified };
      } catch {
        out[path] = null;
      }
    }
    return out;
  })()`);
}

/** The kept files of a phone folder in whichever storage the page uses: in OPFS as `files` reads them; in IndexedDB (no
 *  journal: its die is put whole) each file's size and SHA-256 through the core (`window.__ngfxe.hash`). */
async function keptFiles(p, folder, idb) {
  if (!idb) return files(p, folder);
  const out = {};
  for (const path of ["media/upp.nor", "media/upp.sim", "rtc.txt"]) {
    out[path] = await p.eval(`window.__ngfxe.hash(${JSON.stringify(`${folder}/${path}`)})`).catch(() => null);
  }
  return out;
}

/** The file `path` as the origin keeps it: its size and SHA-256, `null` where there is none. */
function fileAt(p, path, idb) {
  if (idb)
    return (
      p
        .eval(`window.__ngfxe.hash(${JSON.stringify(path)})`)
        // the core's answer for a file that is not there has neither
        .then((x) => (x?.sha256 ? { size: x.size, sha256: x.sha256 } : null))
        .catch(() => null)
    );
  return p.eval(`(async () => {
    let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    const parts = ${JSON.stringify(path)}.split("/");
    try {
      for (const x of parts.slice(0, -1)) d = await d.getDirectoryHandle(x);
      const b = await (await (await d.getFileHandle(parts.at(-1))).getFile()).arrayBuffer();
      const sum = [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))];
      return { size: b.byteLength, sha256: sum.map((x) => x.toString(16).padStart(2, "0")).join("") };
    } catch (e) {
      if (e.name === "NotFoundError") return null;
      throw e;
    }
  })()`);
}

/** The files of a phone folder's memory card (`fileAt`): the one in the slot, the one taken out, and one on its way
 *  between the two. */
async function cardFiles(p, folder, idb) {
  const out = {};
  for (const name of ["upp.mmc", "upp.mmc.out", "upp.mmc.moving"])
    out[name] = await fileAt(p, `${folder}/media/${name}`, idb);
  return out;
}

/** Every file of a phone folder at any depth, as the page reads it from the origin's storage: each one's size and time
 *  by path. Used only to report a failing take-over's changed look (`changedLook`), so a file absent at B's start is
 *  named too; the verdict reads the kept files (`keptFiles`). */
function listing(p, folder) {
  return p.eval(`(async () => {
    let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    for (const x of ${JSON.stringify(folder)}.split("/")) d = await d.getDirectoryHandle(x);
    const out = {};
    const walk = async (dir, at) => {
      for await (const [name, h] of dir.entries()) {
        if (h.kind === "directory") await walk(h, at + name + "/");
        else {
          const f = await h.getFile();
          out[at + name] = { size: f.size, at: f.lastModified };
        }
      }
    };
    await walk(d, "");
    return out;
  })()`);
}

/** Whether two readings of a folder's kept files ([`keptFiles`]) say the same of each file: its size and time (OPFS)
 *  or its size and SHA-256 (IndexedDB). */
function same(a, b) {
  return Object.keys(b).every((k) => {
    const [x, y] = [a[k], b[k]];
    if (x === null || y === null) return x === y;
    return x.size === y.size && (x.sha256 ?? x.at) === (y.sha256 ?? y.at);
  });
}

/** The app opened in another page of browser `b` at `at`, its toasts kept; returns once its Home is listed. */
export async function openApp(b, at, errors) {
  const log = (l) => {
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
  };
  const p = b.cdp
    ? await openPage(b.cdp, "about:blank", log, { windowErrors: true })
    : await b.open(at, { preload: TOASTS, log });
  if (b.cdp) {
    await p.send("Page.addScriptToEvaluateOnNewDocument", { source: TOASTS });
    await p.send("Page.navigate", { url: at });
  }
  await until(
    async () => {
      const s = await state(p);
      return s && s.phase === "ready" && !s.model.scanning ? s : null;
    },
    120000,
    "the app's Home in another page",
  );
  return p;
}

/** A page's running phone past its first commit of the kept state: its state. */
export const committed = (p, n = 1) =>
  until(
    async () => {
      const s = await state(p);
      return s?.phone.state === "running" && (s.core.stats?.persists ?? 0) >= n ? s : null;
    },
    120000,
    "a commit of the running phone's state",
  );

/** Presses the phone instance `name`'s Start on Home as a person does: where it stands still and is what is at its
 *  centre (a page just opened moves its cards while its skins load), checked to have taken (`pressTaken`). */
export async function startCard(p, name) {
  await showPhone(p, name);
  await pressTaken(p, "button", `Start ${name}`, { what: `${name}'s Start`, taken: startTaken, refusal: true });
}

/** Whether the open *Memory card…* has a card in the phone: "" for none, null while it does not say. */
const cardIn = (p) => p.eval(`document.querySelector("[data-card-in]")?.dataset.cardIn ?? null`);

/** *Memory card…* of the phone `name`, opened anew (what was said before gone), and `sel` pressed there. */
async function choose(p, name, sel) {
  await phoneMenu(p, name, "Memory card…", { done: `!!document.querySelector("[data-memory-card]")` });
  await clickSettled(p, sel, "");
}

/** The dialog `sel` closed by Escape, and gone. */
async function away(p, sel = "[data-memory-card]") {
  for (const down of [true, false]) await p.key({ key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 }, down);
  await until(() => p.eval(`!document.querySelector(${JSON.stringify(sel)}) || null`), 10000, `${sel} closed`);
}

/** A card in the slot of the phone `name`: the one a phone new here comes with, or an empty one put in. */
async function withCard(p, name) {
  await phoneMenu(p, name, "Memory card…", { done: `!!document.querySelector("[data-memory-card]")` });
  if ((await cardIn(p)) === "") await clickSettled(p, '[data-card-from="empty"]', "");
  await until(async () => ((await cardIn(p)) ? true : null), 60000, "a card in the phone");
  await away(p);
}

/** Page `p` in front of the browser's others. */
const front = (p) => p.send("Page.bringToFront");

/** Page `p`'s phone stopped, all of its files written. */
async function stopped(p) {
  await stop(p);
  await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
}

/** Sets the origin's quota (`bytes`) or lifts it (`null`): the browser itself refuses what passes it. */
async function quota(p, origin, bytes) {
  await p.send("Storage.overrideQuotaForOrigin", bytes === null ? { origin } : { origin, quotaSize: bytes });
}

/** The origin's storage in use, bytes. */
async function usage(p, origin) {
  return (await p.send("Storage.getUsageAndQuota", { origin })).usage;
}

/** An Export's zip kept past the scene, whose downloads folder goes with it (the evidence of a die that is none of the
 *  states read): where it is. */
function keepExport(file) {
  const to = join(process.env.NGFXE_TEST_TMP ?? tmpdir(), `ngfxe-owner-export-${process.pid}.zip`);
  copyFileSync(file, to);
  return to;
}

/** Every committed state a phone folder has from now on, by its die's SHA-256 as `read` gives it: read every quarter of
 *  a second (a running phone commits every 10 s), the first before this returns, until the function returned is called,
 *  which gives them. */
export async function statesOf(read) {
  const seen = [await read()];
  let on = true;
  const add = async () => {
    const s = await read();
    if (!seen.includes(s)) seen.push(s);
  };
  const reading = (async () => {
    while (on) {
      await sleep(250);
      await add();
    }
  })();
  reading.catch(() => {});
  return async () => {
    on = false;
    await reading;
    await add();
    return seen;
  };
}

export function ownerScenes(h) {
  /** `owner-take-over`: page A runs the phone; page B's Start asks (the phone is open in another tab); *Take it over
   *  here*: A's phone stops at once, A is told, and A writes nothing more (the die and the journal as B left them at
   *  its start, until B's first commit; and none of A's workers writes into the folder from the moment B's start held it,
   *  what A had begun to write there written, to the scene's end: `startHeld`, `writesOnceTaken`); A's Export (its tab brought to the front again, the card's menu and item pressed
   *  through `phoneMenu`) reads a state the folder had as committed meanwhile; B runs it, and goes on committing. */
  async function takeOver() {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    const dl = await h.downloads(b);
    try {
      const made = await h.importDie(a);
      const workersA = await logWrites(a);
      const runA = await powerOn(a, 1);
      const folder = runA.phone.folder.replace(/^this browser's /, "");
      await committed(a);
      const pb = await openApp(b, h.at, errors);
      const workersB = await logWrites(pb);
      const name = (await state(pb)).phones.find((x) => x.key === made.key)?.name;
      await startCard(pb, name);
      const asked = await until(async () => ((await state(pb))?.dialog === "held" ? true : null), 30000, "B asked");
      const words = await pb.eval(`document.querySelector("[data-held-ask]")?.textContent ?? ""`);
      const tookOver = Date.now();
      await pressTaken(pb, "[data-held-ask] button", "Take it over here", {
        what: "Take it over here",
        taken: (s) => s?.dialog !== "held" || null,
      });
      const aStopped = await until(
        async () => {
          const s = await state(a);
          return s && !s.phone.open ? s : null;
        },
        30000,
        "A's phone stopped",
      );
      const runB = await until(
        async () => {
          const s = await state(pb);
          return s?.phone.state === "running" ? s : null;
        },
        90000,
        "B's phone running",
      );
      // B's start writes into the folder too, its last files while the phone runs already: the looks begin after it
      const start = await until(
        async () => startHeld(await loggedWrites(pb, workersB), folder),
        30000,
        "B's start through",
      );
      // from B's start until its first commit: the folder's die and journal as B left them (A writes nothing)
      const idb = String(runA.storage ?? "").includes("IndexedDB");
      const atB = await keptFiles(pb, folder, idb);
      // what a changed look is held to, for its report only: in OPFS the whole folder, so a file made since B's start
      // is named too; in IndexedDB the kept files' readings (the core lists no folder there; it hashes a named file)
      const read = (fixed) => (idb ? fixed : listing(pb, folder).catch(() => fixed));
      const allAtB = await read(atB);
      const steady = [];
      const shown = [];
      const commits = async () => (await state(pb))?.core.stats?.persists ?? 0;
      for (;;) {
        const before = await commits();
        const now = await keptFiles(pb, folder, idb);
        const sample = steadySample(before, await commits(), same(now, atB));
        if (sample === null) break;
        steady.push(sample);
        if (sample === false && shown.length < CHANGES_SHOWN) {
          const ms = Date.now() - tookOver;
          const [all, aState, aSaid] = [
            await read(now),
            await state(a).catch(() => null),
            await toasts(a).catch(() => null),
          ];
          shown.push(
            changedLook({
              look: steady.length,
              ms,
              commits: before,
              atB: allAtB,
              now: all,
              a: {
                said_taken_over: aSaid === null ? null : count(aSaid, "This phone was taken over in another tab"),
                phone_open: aState?.phone?.open ?? null,
                phone_state: aState?.phone?.state ?? null,
              },
            }),
          );
        }
        await sleep(500);
        if (steady.length > 60) break;
      }
      // A's Export, from its Home: the folder's committed state (B's, as it stands)
      await showPhone(a, name).catch(async (e) => {
        const s = await state(a);
        throw new Error(
          `${String(e.message)}; A: route ${s?.route}, phones ${JSON.stringify(s?.phones?.map((x) => [x.key, x.name, x.why]))}, phone ${JSON.stringify(s?.phone ?? null).slice(0, 300)}`,
          { cause: e },
        );
      });
      // A's tab in front again, as a person goes back to it: a page behind another draws no frames (its menu's motion
      // waits on them); its card's menu and the item are pressed where each stands still, checked to have taken
      await b.cdp.send("Target.activateTarget", { targetId: a.targetId });
      await until(() => a.eval(`document.visibilityState === "visible" || null`), 10000, "A's tab in front");
      const commitsBefore = await commits();
      const states = await statesOf(async () =>
        idb
          ? ((await keptFiles(pb, folder, true))["media/upp.nor"]?.sha256 ?? null)
          : (await committedIn(pb, folder)).committed,
      );
      await exportCard(a, name);
      const zipFile = await zipWait(a, dl, errors);
      const zip = readFileSync(zipFile);
      const zipDie = zipEntry(zip, "media/upp.nor");
      const had = await states();
      const commitsAfter = await commits();
      const aSaid = await toasts(a);
      const verdict = steadyVerdict(steady);
      const late = writesOnceTaken(await loggedWrites(a, workersA), folder, start.from);
      const checks = {
        asked: asked === true && words.includes("This phone is open in another tab"),
        a_stopped: !aStopped.phone.open,
        a_told: count(aSaid, "This phone was taken over in another tab") === 1,
        b_runs: runB.phone.state === "running",
        a_writes_nothing: verdict.ok,
        // the log had A's own writes while it ran the phone, saw B take it, and has none since B's start held the folder
        a_logged_no_write: late.before.length > 0 && late.taken !== null && late.after.length === 0,
        a_export_committed: zipDie !== null && had.includes(sha256(zipDie)),
        export_has_no_journal: !(zipNames(zip) ?? []).some((e) => /die\.j[01]$/.test(e.name)),
        plain_words: DIALOG.every((d) => words.includes(d)) && plain(aSaid),
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        storage: runA.storage,
        steady: verdict.words,
        ...changesShown(shown),
        logged: {
          before: late.before.length,
          since_the_press: late.before.filter((x) => x.t >= tookOver),
          taken_ms: late.taken === null ? null : late.taken - tookOver,
          b_start_ms: [start.from - tookOver, start.to - tookOver],
          meanwhile: late.meanwhile.slice(0, 10),
          after: late.after.slice(0, 10),
        },
        files_at_b: atB,
        exported: {
          die: zipDie === null ? null : sha256(zipDie),
          states: had,
          // B's commits while the states were read: more of them than states read, and the exported one may be one missed
          commits: [commitsBefore, commitsAfter],
          kept: checks.a_export_committed ? null : keepExport(zipFile),
        },
        said: aSaid,
        errors,
      };
    } finally {
      dl.remove();
      await b.close();
    }
  }

  /** `owner-wait`: page A runs the phone; page B's Start asks; A's tab closes: B's phone starts by itself, without
   *  *Take it over here*, within the wait (from A's close to B's phone running). */
  async function waitForTab() {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    try {
      const made = await h.importDie(a);
      await powerOn(a, 1);
      await committed(a);
      const pb = await openApp(b, h.at, errors);
      const name = (await state(pb)).phones.find((x) => x.key === made.key)?.name;
      await startCard(pb, name);
      await until(async () => ((await state(pb))?.dialog === "held" ? true : null), 30000, "B asked");
      const t0 = Date.now();
      await b.cdp.send("Target.closeTarget", { targetId: a.targetId });
      const runB = await until(
        async () => {
          const s = await state(pb);
          return s?.phone.state === "running" ? s : null;
        },
        60000,
        "B's phone running by itself",
      );
      const ms = Date.now() - t0;
      const checks = {
        b_runs: runB.phone.state === "running",
        within_the_wait: ms < 30000,
        no_take_over: runB.dialog !== "held",
        no_errors: errors.length === 0,
      };
      return { ok: Object.values(checks).every(Boolean), checks, close_to_running_ms: ms, errors };
    } finally {
      await b.close();
    }
  }

  /** `owner-restored`: the phone made, then two pages opened at once on its `?power=` address (as a browser's tabs
   *  restored together): one runs and keeps it; the other is told it is open in another tab and runs nothing. */
  async function restored() {
    const { b, p: first, errors } = await h.page({ preload: TOASTS });
    try {
      const made = await h.importDie(first);
      const at = `${h.at}${h.at.includes("?") ? "&" : "?"}power=${encodeURIComponent(made.key)}`;
      const [p1, p2] = await Promise.all([openApp(b, at, errors), openApp(b, at, errors)]);
      // one runs it; the other is refused, or asks, within the core's wait and a little more
      const settled = await until(
        async () => {
          const [s1, s2] = [await state(p1), await state(p2)];
          const runs = [s1, s2].filter((s) => s?.phone.state === "running");
          const other = [s1, s2].find((s) => s?.phone.state !== "running");
          const told =
            other !== undefined && (other.dialog === "held" || JSON.stringify(other).includes("open in another tab"));
          return runs.length === 1 && told ? { s1, s2 } : null;
        },
        90000,
        "one page running the phone, the other told",
      );
      const runner = settled.s1.phone.state === "running" ? p1 : p2;
      await committed(runner);
      const [after1, after2] = [await state(p1), await state(p2)];
      const checks = {
        one_runs: [after1, after2].filter((s) => s.phone.state === "running").length === 1,
        it_keeps: (await state(runner)).core.stats.persists >= 1,
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        states: [after1.phone.state, after2.phone.state],
        dialogs: [after1.dialog, after2.dialog],
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** `kept-refused`: the running phone's commits refused by the origin's quota (the browser's own refusal), in
   *  IndexedDB, whose die is put whole each commit (OPFS journal records go into room its files already have, which no
   *  quota takes back; the unit tests cover its cut commits): one notice, quiet retries; with the quota lifted the next
   *  commit is kept, reported once, and the state moves on; then a reload and Export from Home: the committed state, no
   *  journal. */
  async function refused() {
    const { b, p, errors } = await h.page({ preload: TOASTS });
    const dl = await h.downloads(b);
    const origin = new URL(h.at).origin;
    try {
      const made = await h.importDie(p);
      const run = await powerOn(p, 1);
      const folder = run.phone.folder.replace(/^this browser's /, "");
      // the quota passed before the first commit, which carries the boot's own writes: a record the journal has no room
      // for yet (a write within a file's room is never refused, whatever the quota)
      const idb = String(run.storage ?? "").includes("IndexedDB");
      // the state the folder holds: OPFS's die with its journal's newest record over it, IndexedDB's die record
      const held = async () => {
        if (!idb) return committedIn(p, folder);
        const { "media/upp.nor": d, ...beside } = await keptFiles(p, folder, true);
        const sums = Object.fromEntries(Object.entries(beside).map(([f, x]) => [f, x?.sha256 ?? null]));
        return { committed: d?.sha256 ?? null, newest: null, beside: sums };
      };
      const before = await held();
      await quota(p, origin, (await usage(p, origin)) + 16 * 1024);
      // a refusal reported, then quiet for at least two more periodic attempts (10 s, then 20 s)
      await told(
        p,
        until(async () => (count(await toasts(p), "could not be kept") >= 1 ? true : null), 60000, "the refusal"),
      );
      await sleep(32000);
      const during = await toasts(p);
      // what the folder holds while it refuses: one moment's die, card and clock
      const refusedState = await held();
      await quota(p, origin, null);
      await until(async () => (count(await toasts(p), "is kept again") >= 1 ? true : null), 200000, "kept again");
      const again = await held();
      const said = await toasts(p);
      // reload, then Export from Home
      await stop(p);
      await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
      const kept = await held();
      await p.reload();
      await until(
        async () => {
          const s = await state(p);
          return s && s.phase === "ready" && !s.model.scanning ? s : null;
        },
        120000,
        "Home after the reload",
      );
      const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;
      await exportCard(p, name);
      const zip = readFileSync(await zipWait(p, dl, errors));
      const zipDie = zipEntry(zip, "media/upp.nor");
      const checks = {
        refused_said_once: count(during, "could not be kept") === 1 && count(during, "Save a snapshot") >= 1,
        // and nothing else is said of it: no file, no error of the browser's
        nothing_raw: !during.some(raw),
        still_whole: refusedState.committed !== null,
        not_kept_again_while_refused: count(during, "is kept again") === 0,
        kept_again_said_once: count(said, "is kept again") === 1,
        // the commit after the quota went holds what the refused ones carried: the state moved on (OPFS: a newer
        // record over the state before)
        record_after: idb
          ? again.committed !== null && again.committed !== before.committed
          : again.newest !== null && (before.newest === null || again.newest > before.newest),
        export_committed: zipDie !== null && sha256(zipDie) === kept.committed,
        export_of_one_moment: Object.entries(kept.beside).every(([f, sum]) => {
          const there = zipEntry(zip, f);
          return (there === null ? null : sha256(there)) === sum;
        }),
        export_has_no_journal: !(zipNames(zip) ?? []).some((e) => /die\.j[01]$/.test(e.name)),
        plain_words: plain(said),
        no_errors: errors.length === 0,
      };
      return { ok: Object.values(checks).every(Boolean), checks, said, before, refusedState, again, kept, errors };
    } finally {
      await quota(p, origin, null).catch(() => {});
      dl.remove();
      await b.close();
    }
  }

  /** `kept-unopened`: the origin's quota passed before the phone starts, so its keep cannot open: the phone runs
   *  anyway, the bar's mark up while it lasts, reported once; a snapshot comes as a download; with the quota lifted the
   *  keep opens by itself (the mark gone, "kept from now on" reported once) and the state is kept. */
  async function unopened() {
    const { b, p, errors } = await h.page({ preload: TOASTS });
    const dl = await h.downloads(b);
    const origin = new URL(h.at).origin;
    try {
      const made = await h.importDie(p);
      await quota(p, origin, (await usage(p, origin)) + 64 * 1024);
      const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;
      const run = await powerOn(p, 1, name);
      const mark = () => p.eval(`document.querySelector("[data-not-kept]")?.getAttribute("title") ?? null`);
      const marked = await until(mark, 30000, "the bar's mark");
      await sleep(20000);
      const still = await mark();
      const said = await toasts(p);
      // Stop's dialog says it too, and promises nothing: a snapshot first, no switching off
      await askStop(p);
      const asked = await stopDialog(p);
      await answerStop(p, "Cancel");
      // a snapshot: a download, whatever the storage
      await click(p, '[role="menuitem"]', "Emulator");
      await click(p, '[role="menuitem"]', "Save snapshot");
      const snap = await dl.wait(".snap");
      const snapBytes = statSync(snap).size;
      await quota(p, origin, null);
      await told(
        p,
        until(async () => (count(await toasts(p), "kept from now on") >= 1 ? true : null), 60000, "kept again"),
      );
      const gone = await until(async () => ((await mark()) === null ? true : null), 15000, "the mark gone");
      const kept = await committed(p, 1);
      const after = await toasts(p);
      const checks = {
        runs: run.phone.state === "running",
        marked: marked !== null && marked.includes("Save a snapshot") && still !== null,
        said_once: count(said, "can't be kept here") === 1,
        stop_says_it:
          asked?.unsaved?.startsWith("This phone isn't being saved (") === true &&
          asked.rows.map((r) => r.choice).join() === "snapshot,now,delete" &&
          asked.focus === "snapshot",
        snapshot_downloaded: snapBytes > 0,
        kept_from_now_on_once: count(after, "kept from now on") === 1,
        // and that is the end of it
        nothing_more: count(after, "could not be kept") === 0 && count(after, "kept again") === 0,
        mark_gone: gone === true,
        kept_after: kept.core.stats.persists >= 1,
        plain_words: plain(after),
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        said: after,
        mark: marked,
        asked,
        snapshot: snapBytes,
        errors,
      };
    } finally {
      await quota(p, origin, null).catch(() => {});
      dl.remove();
      await b.close();
    }
  }

  /** `owner-late-list`: page B takes the phone over while page A's list of the files that came with it (`prebuilt.tsv`)
   *  is on its way into the folder, held back until B has the phone (`LATE_LIST`). A then writes nothing there. B, which
   *  did not make the phone, makes the list itself once its *Phone content* is opened: the same, byte for byte. */
  async function lateList() {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    try {
      const made = await h.importDie(a);
      const workersA = await logWrites(a);
      await holdList(a);
      const runA = await powerOn(a, 1);
      const folder = runA.phone.folder.replace(/^this browser's /, "");
      const idb = String(runA.storage ?? "").includes("IndexedDB");
      await until(() => heldList(a, workersA), 120000, "page A's list on its way into the folder");
      const pb = await openApp(b, h.at, errors);
      const workersB = await logWrites(pb);
      await startCard(pb, (await state(pb)).phones.find((x) => x.key === made.key)?.name);
      await until(async () => ((await state(pb))?.dialog === "held" ? true : null), 30000, "B asked");
      await pressTaken(pb, "[data-held-ask] button", "Take it over here", {
        what: "Take it over here",
        taken: (s) => s?.dialog !== "held" || null,
      });
      const once = async () => writesOnceTaken(await loggedWrites(a, workersA), folder);
      await until(async () => (await once()).taken, 30000, "the phone taken from page A");
      await until(async () => ((await state(a))?.phone.open === false ? true : null), 30000, "A's phone stopped");
      const list = await heldList(a, workersA, { go: true });
      const runB = await until(
        async () => {
          const s = await state(pb);
          return s?.phone.state === "running" ? s : null;
        },
        90000,
        "B's phone running",
      );
      // the page that makes a phone asks for its list by itself; any other one does as it shows the phone's files
      await menuSection(pb, "files");
      const own = async () => (await loggedWrites(pb, workersB)).some((x) => x.file.endsWith("/prebuilt.tsv"));
      const madeByB = await until(async () => ((await own()) ? true : null), 60000, "B's own list").catch(() => false);
      await sleep(3000);
      const kept = await fileAt(pb, `${folder}/prebuilt.tsv`, idb);
      const late = await once();
      const checks = {
        held_until_taken: list?.held > 0,
        a_logged_no_write: late.after.length === 0,
        b_runs: runB.phone.state === "running",
        b_makes_the_list: madeByB,
        same_list: kept !== null && kept.sha256 === sha256(Buffer.from(list?.tsv ?? "")),
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        storage: runA.storage,
        after: late.after.slice(0, 10),
        list: { held: list?.held, bytes: Buffer.byteLength(list?.tsv ?? ""), kept },
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** `owner-late-write` (--die: a phone's that has a second memory file, `upp.nand`, and a slot for a memory card):
   *  page A's worker stands still in the middle of its step, right before a write of its phone's state (`stillAt`), as
   *  when the system puts a page to sleep. In IndexedDB that write has the whole memory card in it: the storage refused
   *  the one before. Page B takes the phone over. In IndexedDB it runs there meanwhile, is stopped, its card taken out,
   *  and runs again, paused, its state kept; in OPFS it waits for A's files. Then A goes on. What it does then changes
   *  nothing of the state B's phone runs from: each memory file, the card, the SIM card and the clock stay as B keeps
   *  them, A's phone stops, and A is told once. B's phone started from the last state A's kept, both memory files of
   *  it: in IndexedDB the one before the stop, in OPFS the last one A wrote as it went on. There A slept longer than it
   *  goes between two writes, and hears late that its phone was taken, so it writes twice at least.
   *
   *  A round in which A did not stand still before such a write, and which left what B keeps as it was, says nothing of
   *  the rest: it is `not_built`, and is done again, three in all. None built is a failure of its own. */
  async function lateWrite() {
    const notBuilt = [];
    while (notBuilt.length < 3) {
      const r = await lateWriteOnce();
      if (r.not_built === undefined) return { ...r, not_built: notBuilt };
      notBuilt.push(r.not_built);
    }
    return { ok: false, error: "not built: page A never stood still before such a write", not_built: notBuilt };
  }

  async function lateWriteOnce() {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    const [card, out] = ["media/upp.mmc", "media/upp.mmc.out"];
    const names = ["media/upp.nor", "media/upp.nand", card, out, "media/upp.sim", "rtc.txt"];
    try {
      if (b.cdp) hearsLate(a, b.cdp, 1000);
      const made = await h.importDie(a);
      const name = made.name;
      await withCard(a, name);
      const runA = await powerOn(a, 1);
      const folder = runA.phone.folder.replace(/^this browser's /, "");
      const idb = String(runA.storage ?? "").includes("IndexedDB");
      // without a debugger, as long as B needs meanwhile: in OPFS not the 30 s a start waits for another page's open
      // files
      const still = await stillAt(a, b.cdp, idb ? 120_000 : 25_000);
      const pb = await openApp(b, h.at, errors);
      const kept = async () => {
        const all = {};
        for (const x of names) all[x] = await fileAt(pb, `${folder}/${x}`, idb);
        return all;
      };
      const locks = () => pb.eval(`navigator.locks.query().then((q) => q.held.map((l) => l.name))`);
      // a stop while a file of A's is on its way too would have B wait for that one: the next write then
      let stood = null;
      for (let tries = 0; stood === null && tries < 6; tries++) {
        await still.arm(idb);
        // the browser's refusals make the app wait longer each time: 10 s, then 20 s and 40 s
        stood = await until(() => still.at(), 150000, "page A still before a write of its phone's state");
        if ((await locks()).includes(`ngfxe-change:${folder}`)) {
          await still.go();
          stood = null;
        }
      }
      if (stood === null) return { not_built: "a file of A's was on its way each time" };
      const atStop = await kept();
      await front(pb);
      await startCard(pb, name);
      await until(async () => ((await state(pb))?.dialog === "held" ? true : null), 30000, "B asked");
      const tookOver = Date.now();
      await pressTaken(pb, "[data-held-ask] button", "Take it over here", {
        what: "Take it over here",
        taken: (s) => s?.dialog !== "held" || null,
      });
      const runsB = (ms) =>
        until(
          async () => {
            const s = await state(pb);
            return s?.phone.state === "running" ? s : null;
          },
          ms,
          "B's phone running",
        );
      // B's phone running, paused at once: its state is kept then, and nothing of it is written until it goes on
      const pausedB = async () => {
        await told(pb, runsB(90000));
        await altShift(pb, KEYS.p);
        await until(
          async () => {
            const s = await state(pb);
            return s?.phone.paused && (s.core.stats?.persists ?? 0) > 0 ? s : null;
          },
          30000,
          "B's phone paused, its state kept",
        );
        await sleep(2000);
      };
      const meanwhile = await runsB(idb ? 90000 : 8000).then(
        () => true,
        () => false,
      );
      // what B's phone began with: the state before the stop, or what A wrote as it went on
      const whole = () => ["nor", "nand"].map((file) => ({ file, at: 0, ...atStop[`media/upp.${file}`] }));
      let [before, from] = [null, null];
      if (meanwhile) {
        await committed(pb);
        from = await startHolds(pb, folder, idb, whole());
        await stopped(pb);
        await choose(pb, name, "[data-card-out]");
        await until(async () => ((await cardIn(pb)) === "" ? true : null), 30000, "the card out of B's phone");
        await away(pb);
        await startCard(pb, name);
        await pausedB();
        before = await kept();
      }
      if (!idb) await sleep(Math.max(0, stood + WRITES_EVERY_MS + 1000 - Date.now()));
      const wentOn = Date.now();
      await still.go();
      await until(async () => ((await state(a))?.phone.open === false ? true : null), 30000, "A's phone stopped");
      if (!meanwhile) await pausedB();
      const atB = before ?? (await kept());
      await sleep(3000);
      const now = await kept();
      const { on, after, undone } = await still.after();
      const changed = folderChanges(atB, now);
      // a round that changed what B keeps is judged, whatever was in the write
      const untouched = Object.keys(changed).length === 0;
      if (idb && untouched && !after.some((x) => x.what === `${folder}/${card}`))
        return { not_built: { without_the_card: after.map((x) => x.what), undone } };
      const late = idb ? [] : await still.late(atStop["media/upp.nor"]?.size);
      from ??= await startHolds(pb, folder, idb, late);
      const said = await toasts(a);
      const hadCard = atStop[card]?.sha256;
      const checks = {
        stood_still: stood !== null && on !== null && on >= wentOn,
        b_waits_for_open_files: meanwhile === idb,
        both_memories: atB["media/upp.nor"] !== null && atB["media/upp.nand"] !== null,
        a_wrote_twice: idb || !b.cdp || after.length >= 2,
        a_s_write_has_the_card: !idb || after.some((x) => x.what === `${folder}/${card}`),
        b_from_a_s_last_state: from.other.length === 0 && from.nor + from.nand > 0,
        card_as_b_has_it:
          hadCard !== undefined && atB[idb ? out : card]?.sha256 === hadCard && atB[idb ? card : out] === null,
        state_untouched: untouched,
        a_told_once: count(said, "This phone was taken over in another tab") === 1,
        b_paused_still: (await state(pb))?.phone.paused === true,
        plain_words: plain(said),
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        storage: runA.storage,
        ms: { stood: stood - tookOver, on: wentOn - tookOver },
        a_wrote: after.map((x) => ({ ...x, t: x.t - tookOver })),
        undone,
        a_wrote_anew: late.filter((x) => x.again).length,
        changed,
        b_from: from,
        at_stop: atStop,
        at_b: atB,
        said,
        said_b: await toasts(pb),
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** `owner-card` (--die: a phone's that has a slot for a memory card): page A runs its phone with a card in it (the one a
   *  new phone comes with, or an empty one put in) and pauses it, so nothing of it is written meanwhile. Page B's
   *  *Memory card…* then takes the card out, and puts another in: each is refused, its dialog says why, and the card's
   *  files stay as they were, byte for byte; B's *Phone content* says that the phone runs in another tab. A's phone runs
   *  on, keeps its state and stops; B's *Take out* then takes out the card as A left it. */
  async function card() {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    const wrong = (p) => p.eval(`document.querySelector('[data-memory-card] [role="alert"]')?.textContent ?? null`);
    try {
      const made = await h.importDie(a);
      await withCard(a, made.name);
      const runA = await powerOn(a, 1);
      const folder = runA.phone.folder.replace(/^this browser's /, "");
      const idb = String(runA.storage ?? "").includes("IndexedDB");
      await committed(a);
      await altShift(a, KEYS.p);
      await until(async () => ((await state(a))?.phone.paused ? true : null), 10000, "A's phone paused");
      const pb = await openApp(b, h.at, errors);
      await until(
        async () => {
          const s = await state(pb);
          return s && !s.dspBusy && s.phones.some((x) => x.key === made.key && x.why === null) ? s : null;
        },
        120000,
        "the phone listed in page B",
      );
      const before = await cardFiles(pb, folder, idb);
      const said = {};
      for (const [what, sel] of [
        ["out", "[data-card-out]"],
        ["in", '[data-card-from="empty"]'],
      ]) {
        await choose(pb, made.name, sel);
        said[what] = await until(() => wrong(pb), 20000, "why the card stays").catch(() => null);
        await away(pb);
      }
      const after = await cardFiles(pb, folder, idb);
      await phoneMenu(pb, made.name, "Phone content…", { done: `!!document.querySelector("[data-files-dialog]")` });
      const listed = await until(
        () =>
          pb.eval(`(() => {
            const t = document.querySelector("[data-files-dialog]")?.textContent ?? "";
            return t.includes("It runs in another tab") ? t : null;
          })()`),
        60000,
        "where the phone runs",
      ).catch(() => null);
      await away(pb, "[data-files-dialog]");
      // A's phone on again: it keeps its state, card and all, and stops
      await front(a);
      const n = (await state(a)).core.stats?.persists ?? 0;
      await altShift(a, KEYS.p);
      const on = await committed(a, n + 1);
      await stopped(a);
      const left = await cardFiles(a, folder, idb);
      await front(pb);
      await choose(pb, made.name, "[data-card-out]");
      const gone = await until(async () => ((await cardIn(pb)) === "" ? true : null), 30000, "the card out").catch(
        () => null,
      );
      const taken = await cardFiles(pb, folder, idb);
      const held = /this phone is open in another tab: close it there first/;
      const checks = {
        card_in: before["upp.mmc"] !== null && before["upp.mmc.out"] === null,
        out_refused: held.test(said.out ?? ""),
        in_refused: held.test(said.in ?? ""),
        untouched: JSON.stringify(after) === JSON.stringify(before),
        listed_as_elsewhere: listed !== null,
        a_runs_on: on.phone.state === "running",
        out_once_stopped: gone === true && taken["upp.mmc"] === null,
        as_a_left_it: left["upp.mmc"] !== null && taken["upp.mmc.out"]?.sha256 === left["upp.mmc"].sha256,
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        storage: runA.storage,
        said,
        files: { before, after, left, taken },
        errors,
      };
    } finally {
      await b.close();
    }
  }

  return {
    "owner-card": card,
    "owner-late-list": lateList,
    "owner-late-write": lateWrite,
    "owner-take-over": takeOver,
    "owner-wait": waitForTab,
    "owner-restored": restored,
    "kept-refused": refused,
    "kept-unopened": unopened,
  };
}
