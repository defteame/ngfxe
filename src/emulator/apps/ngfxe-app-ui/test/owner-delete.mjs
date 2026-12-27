// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scene of what another page may not delete: a phone that one page runs is neither deleted nor reset by a second
// page, and *Clear all data* deletes nothing there, each said with the phone's name; once the first page's process is gone
// (`Page.crash`, as a browser ends a tab), all three are done. In either store (`?store=idb`). The pages and the die's
// phone are the harness's (`h`); the driving is drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { altShift, clickSettled, KEYS, phoneMenu, powerOn, state } from "./drive.mjs";
import { committed, openApp, TOASTS } from "./owner.mjs";
import { loggedWrites, logWrites } from "./writes.mjs";

/** Every file the core keeps, by its path: its size and SHA-256, read in the page from the origin's OPFS or IndexedDB;
 *  in IndexedDB the mark of a phone's folder too (`Store::claim`), as `mark:<folder>`. */
function allFiles(p, idb) {
  return p.eval(`(async () => {
    const out = {};
    const add = async (path, bytes) => {
      const sum = [...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))];
      out[path] = { size: bytes.byteLength, sha256: sum.map((x) => x.toString(16).padStart(2, "0")).join("") };
    };
    if (${JSON.stringify(idb)}) {
      const asked = (r) => new Promise((ok, no) => {
        r.onsuccess = () => ok(r.result);
        r.onerror = () => no(r.error);
      });
      const db = await asked(indexedDB.open("ngfxe"));
      if (db.objectStoreNames.contains("files")) {
        const files = db.transaction("files").objectStore("files");
        const [names, values] = await Promise.all([asked(files.getAllKeys()), asked(files.getAll())]);
        for (const [i, name] of names.entries()) {
          if (typeof name === "string") await add(name, values[i]);
          else out[name.join(":")] = { mark: values[i] };
        }
      }
      db.close();
      return out;
    }
    const walk = async (dir, at) => {
      for await (const [name, h] of dir.entries()) {
        if (h.kind === "directory") await walk(h, at + name + "/");
        else await add(at + name, await (await h.getFile()).arrayBuffer());
      }
    };
    const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe").catch(() => null);
    if (root) await walk(root, "");
    return out;
  })()`);
}

/** Whether the core keeps a file at `path`, read in the page from the origin's OPFS or IndexedDB. Its bytes are not read:
 *  a file the phone is writing would refuse it. */
function isKept(p, path, idb) {
  return p.eval(`(async () => {
    const path = ${JSON.stringify(path)};
    if (${JSON.stringify(idb)}) {
      const asked = (r) => new Promise((ok, no) => {
        r.onsuccess = () => ok(r.result);
        r.onerror = () => no(r.error);
      });
      const db = await asked(indexedDB.open("ngfxe"));
      const there = db.objectStoreNames.contains("files");
      const n = there ? await asked(db.transaction("files").objectStore("files").count(path)) : 0;
      db.close();
      return n > 0;
    }
    const dirs = ["ngfxe", ...path.split("/")];
    const name = dirs.pop();
    try {
      let d = await navigator.storage.getDirectory();
      for (const x of dirs) d = await d.getDirectoryHandle(x);
      await d.getFileHandle(name);
      return true;
    } catch (e) {
      if (e.name === "NotFoundError") return false;
      throw e;
    }
  })()`);
}

/** What the page's message line says once it matches `re`, and after how long, ms: null where it never did. */
function saidIn(p, re, ms = 20000) {
  return p.eval(`(async () => {
    const from = performance.now();
    for (;;) {
      const text = window.__ngfxe.state().message?.text ?? "";
      const ms = Math.round(performance.now() - from);
      if (${re}.test(text)) return { text, ms };
      if (ms > ${ms}) return null;
      await new Promise((ok) => setTimeout(ok, 20));
    }
  })()`);
}

/** How long after now the lock `name` is held by no page of the browser, ms: null where it still is after `ms`. */
function lockGone(p, name, ms = 30000) {
  return p.eval(`(async () => {
    const from = performance.now();
    for (;;) {
      const { held } = await navigator.locks.query();
      const ms = Math.round(performance.now() - from);
      if (!held.some((l) => l.name === ${JSON.stringify(name)})) return ms;
      if (ms > ${ms}) return null;
      await new Promise((ok) => setTimeout(ok, 5));
    }
  })()`);
}

/** The question on the page answered with `yes`, and gone: while it fades it still takes the next press. */
async function yesTo(p, yes) {
  await clickSettled(p, '[role="alertdialog"] button', yes);
  await until(
    () => p.eval(`!document.querySelector('[role="alertdialog"]') || null`),
    10000,
    `the question answered with "${yes}" gone`,
  );
}

/** The card's menu item `item` of the phone `name`, and its question answered with `yes`. */
async function answered(p, name, item, yes) {
  await phoneMenu(p, name, item, { done: `!!document.querySelector('[role="alertdialog"]')` });
  await yesTo(p, yes);
}

/** Settings › Storage… opened, its *Clear all data* pressed and its question answered yes. */
async function clearAll(p) {
  await clickSettled(p, 'button[aria-label="Settings"]', "");
  await clickSettled(p, '[data-setting="storage"]', "");
  await until(() => p.eval(`!!document.querySelector("[data-storage-rows]") || null`), 30000, "Storage's rows");
  await clickSettled(p, "[data-storage-clear]", "");
  await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]') || null`), 10000, "the question");
  await clickSettled(p, '[role="alertdialog"] button', "Clear all data");
}

/** `owner-delete`: page A runs the phone, paused, so nothing of it is written meanwhile. Page B's *Delete phone instance…*,
 *  *Reset to factory state…* and *Clear all data* are each refused, naming the phone, and every file is there after, the
 *  phone's kept state byte for byte; A's phone runs on. Then A's process ends: B resets the phone (while a lock held a
 *  second longer still goes), deletes it, and clears all data. */
export async function ownerDelete(h) {
  const { b, p: a, errors } = await h.page({ preload: TOASTS });
  const front = (p) => b.cdp.send("Target.activateTarget", { targetId: p.targetId });
  try {
    const made = await h.importDie(a);
    const runA = await powerOn(a, 1);
    const folder = runA.phone.folder.replace(/^this browser's /, "");
    const idb = String(runA.storage ?? "").includes("IndexedDB");
    const lock = `ngfxe-phone:${folder}`;
    await committed(a);
    const workers = await logWrites(a);
    // a phone new in a page has its state kept once more as the page reads which files came with it, paused or not
    const list = `${folder}/prebuilt.tsv`;
    await until(() => isKept(a, list, idb), 60000, "A's list of the files of a new phone");
    await altShift(a, KEYS.p);
    await until(async () => ((await state(a))?.phone.paused ? true : null), 10000, "A's phone paused");
    const pb = await openApp(b, h.at, errors);
    const listed = async () => {
      const s = await state(pb);
      return s && s.phase === "ready" && !s.model.scanning && s.phones.some((x) => x.key === made.key) ? s : null;
    };
    await until(async () => ((await listed())?.dspBusy === false ? true : null), 120000, "the phone listed in page B");

    // while A runs it: each refused, and nothing gone
    const before = await allFiles(pb, idb);
    const since = Date.now();
    await answered(pb, made.name, "Delete phone instance…", "Delete it");
    const deleted = await saidIn(pb, /was not deleted: /);
    await until(listed, 30000, "the phone listed after its deletion was refused");
    await answered(pb, made.name, "Reset to factory state…", "Reset it");
    const reset = await saidIn(pb, /was not reset: /);
    await until(listed, 30000, "the phone listed after its reset was refused");
    await clearAll(pb);
    const cleared = await until(
      () => pb.eval(`document.querySelector('[data-storage-dialog] [role="alert"]')?.textContent ?? null`),
      20000,
      "why nothing was cleared",
    ).catch(() => null);
    const esc = { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 };
    for (const type of ["keyDown", "keyUp"]) await pb.send("Input.dispatchKeyEvent", { type, ...esc });
    await until(() => pb.eval(`!document.querySelector("[data-storage-dialog]") || null`), 10000, "Storage… closed");
    const after = await allFiles(pb, idb);
    const gone = Object.keys(before).filter((f) => after[f] === undefined);
    const state0 = ["media/upp.nor", "media/upp.sim", "die.j0", "die.j1", "phone.toml", "options.toml"];
    const changed = state0.filter(
      (f) => JSON.stringify(before[`${folder}/${f}`]) !== JSON.stringify(after[`${folder}/${f}`]),
    );
    // what page A wrote meanwhile, for a failure's words
    const wrote = (await loggedWrites(a, workers)).filter((x) => x.t >= since);
    const still = await listed();

    // A's phone on again: it keeps its state
    await front(a);
    const n = (await state(a)).core.stats?.persists ?? 0;
    await altShift(a, KEYS.p);
    const on = await committed(a, n + 1);
    const soFar = [...errors];

    // A's process ended: its lock goes with it
    await front(pb);
    const going = lockGone(pb, lock);
    await Promise.race([a.send("Page.crash").catch(() => {}), sleep(3000)]);
    const goneIn = await going;
    // a lock that goes while a change waits for it refuses nothing: held here a second from the press on
    await phoneMenu(pb, made.name, "Reset to factory state…", {
      done: `!!document.querySelector('[role="alertdialog"]')`,
    });
    await pb.eval(`void navigator.locks.request(${JSON.stringify(lock)}, () => new Promise((ok) => {
      addEventListener("pointerup", () => setTimeout(ok, 1000), { once: true, capture: true });
    }))`);
    await clickSettled(pb, '[role="alertdialog"] button', "Reset it");
    const afresh = await saidIn(pb, /will start afresh from its flash image/);
    await until(listed, 30000, "the phone listed after its reset");
    const reset1 = await allFiles(pb, idb);
    await answered(pb, made.name, "Delete phone instance…", "Delete it");
    const away = await saidIn(pb, /is deleted/);
    const deleted1 = await allFiles(pb, idb);
    await pb.eval("window.__before = true");
    await clearAll(pb);
    await until(
      async () => {
        const s = await pb.eval("window.__before === true ? null : window.__ngfxe?.state() ?? null").catch(() => null);
        return s && s.phase === "ready" && !s.model.scanning ? s : null;
      },
      120000,
      "the page loaded again, all data cleared",
    );
    const left = Object.keys(await allFiles(pb, idb)).filter((f) => !f.startsWith("config/"));

    const why = "it is open in another tab. Close it there, then try again.";
    const checks = {
      delete_refused: deleted?.text === `${made.name} was not deleted: ${why}`,
      reset_refused: reset?.text === `${made.name} was not reset: ${why}`,
      clear_refused:
        cleared === `Nothing was deleted: ${made.name} is open in another tab. Close it there, then try again.`,
      nothing_gone: still !== null && gone.length === 0,
      state_untouched: changed.length === 0,
      a_runs_on: on.phone.state === "running",
      lock_goes_with_its_page: goneIn !== null,
      reset_waits_for_a_lock_that_goes: afresh !== null && afresh.ms >= 500,
      reset_after: reset1[`${folder}/media/upp.nor`] === undefined,
      deleted_after:
        away !== null && !Object.keys(deleted1).some((f) => f.startsWith(`${folder}/`) || f === `mark:${folder}`),
      cleared_after: left.length === 0,
      no_errors: soFar.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      storage: runA.storage,
      said: { deleted, reset, cleared, afresh, away },
      lock_gone_ms: goneIn,
      gone,
      changed,
      a_wrote: wrote.slice(0, 10).map((x) => ({ ...x, t: x.t - since })),
      left,
      errors,
    };
  } finally {
    await b.close();
  }
}
