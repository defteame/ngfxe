// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scenes of the app left for another site (a page served on another port) and back by Back: a phone running,
// its kept state committed. How it came back is reported (from the back-forward cache, then the reload `app/leave.ts`
// asks for; or by a plain load, with Chrome's reasons) and checked: the kept state whole (as kept.mjs reads it),
// nothing committed while away and nothing by the return but by the phone that runs again, the left page's worker gone
// and the core's files reopened with no handle refused, the phone's Web Lock let go while away and held again, the phone
// running again (by itself where the browser had kept the page, or never told it that it was left,
// `store/closedPage.ts`; else by its Start), and a clean stop leaving no journal; that a page back from the cache shows
// the start, neither the phone it left with nor a failure, before it loads again; and that the tab's history and the
// page's address are as the leaving left them, though the start puts its own entry in its own place
// (`app/loadBar.ts`). The lock while away is read from the app's origin by a probe tab on a static file
// (`LICENSE.txt`). The return is judged once settled, in the document that showed last (`returned`).
//
// Once with a mouse, once with a finger (a phone's viewport). The page, the die's phone and the address are the
// harness's (`h`); the driving is drive.mjs's.
import { createServer } from "node:http";

import { openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { isDown, keyCentre, powerOn, settledCentre, showPhone, state, stop, untilMachine } from "./drive.mjs";
import { committedIn } from "./kept.mjs";
import { TOASTS, toasts } from "./owner.mjs";

/** A phone's viewport: 390 × 844 at 3 dppx, touch (the harness's `viewport`). */
const PHONE = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };

/** The install offer dismissed before the page's scripts run, as its *Not now* keeps it (`../src/model/pwa/offer.ts`'s
 *  `DISMISSED_KEY`, on Android `ANDROID_DISMISSED_KEY`): shown once a phone has run here, it would cover Home's foot at
 *  the return, where the last phone's Start is under a finger (`./pwa.mjs` has the offer's own scenes). */
const NO_OFFER = `try {
  for (const k of ["", ".android"]) localStorage.setItem("ngfxe.install.dismissed" + k, "1");
} catch {}`;

/** The page's own record of its comings and goings, kept across loads in the tab (`sessionStorage`): each `pageshow`
 *  (persisted: back from the back-forward cache) and `pagehide` (persisted: kept in it), with the load's navigation
 *  type (`navigate`, `reload`, `back_forward`) and the document's mark (`window.__shownDoc`: kept by a page back from
 *  the cache, new on each load). */
const SHOWS = `(() => {
  const KEY = "ngfxe.test.shows";
  const doc = Math.random().toString(36).slice(2);
  window.__shownDoc = doc;
  const note = (kind, e) => {
    try {
      const list = JSON.parse(sessionStorage.getItem(KEY) ?? "[]");
      const nav = performance.getEntriesByType("navigation")[0]?.type ?? null;
      list.push({ kind, persisted: !!e.persisted, nav, doc });
      sessionStorage.setItem(KEY, JSON.stringify(list));
    } catch {
      // no session storage: the record is left out
    }
  };
  addEventListener("pageshow", (e) => note("show", e));
  // the page's own entry put in its own place as it starts (app/loadBar.ts): the address it had and has
  const was = location.href;
  window.navigation?.addEventListener("currententrychange", (e) => {
    if (e.navigationType === "replace") window.__ownEntry = [was, location.href, history.length];
  });
  addEventListener("pagehide", (e) => {
    note("hide", e);
    // asked for as the page is left, so it runs after the page's own listener at the return (app/leave.ts), whose load
    // is on its way then: whether the app is still on the page
    addEventListener(
      "pageshow",
      (back) => {
        if (!back.persisted) return;
        const starting = document.querySelector('#root [aria-busy="true"]') !== null;
        const app = document.querySelector('#root canvas, [role="dialog"], [role="alertdialog"]') !== null;
        sessionStorage.setItem(KEY + ".covered", String(starting && !app));
      },
      { once: true },
    );
  });
})();`;

/** The page's record of its comings and goings (`SHOWS`). */
const shows = (p) => p.eval(`JSON.parse(sessionStorage.getItem("ngfxe.test.shows") ?? "[]")`);

/** The record from entry `from` on, and the mark of the document reading it. */
const showsNow = (p, from) =>
  p.eval(
    `({ since: JSON.parse(sessionStorage.getItem("ngfxe.test.shows") ?? "[]").slice(${String(from)}), doc: window.__shownDoc ?? null })`,
  );

/** How long the return is waited for to settle (`returned`), ms: past it, it is judged as it stands. */
const SETTLE_MS = 20000;

/** A settled return (`showsNow`'s): the record's last entry is a `pageshow` of the reading document and, after a return
 *  from the cache, the reload's show after it (app/leave.ts reloads such a page). */
function returned(r) {
  const last = r.since.at(-1);
  if (last?.kind !== "show" || last.doc !== r.doc) return false;
  const restoredAt = r.since.findIndex((x) => x.kind === "show" && x.persisted);
  return restoredAt < 0 || r.since.slice(restoredAt + 1).some((x) => x.kind === "show" && x.nav === "reload");
}

/** For evidence only (no row sets them): `NGFXE_TEST_HOLD_RELOAD_MS` holds each document request of the app's origin
 *  after Back this long (the DevTools' `Fetch`), so a page back from the cache is read while its reload is on its way;
 *  `NGFXE_TEST_BYPASS_SW=1` makes the page's requests bypass its service worker, which would otherwise answer them
 *  before the hold. */
const HOLD_RELOAD_MS = Number(process.env.NGFXE_TEST_HOLD_RELOAD_MS ?? "0");
const BYPASS_SW = process.env.NGFXE_TEST_BYPASS_SW === "1";

/** For evidence only too: `NGFXE_TEST_BUSY_MS` keeps the page's thread busy this long from the moment it has let itself
 *  be left (`beforeunload`, which the browser waits for), as a loaded computer does: the browser waits a few seconds only
 *  for such a page and may then put it away untold. */
const BUSY_MS = Number(process.env.NGFXE_TEST_BUSY_MS ?? "0");

/** The note the page keeps of its running phone and the last left page's word (`store/closedPage.ts`), by their ids: the
 *  page come back goes by both. */
const NOTE = `JSON.parse(sessionStorage.getItem("ngfxe.running") ?? "null")?.id ?? null`;
const WORD = `JSON.parse(localStorage.getItem("ngfxe.left") ?? "null")`;

/** The locks the app's origin holds now, by name, as its probe asks (`navigator.locks.query()`). */
const held = (probe) => probe.eval("navigator.locks.query().then((q) => q.held.map((l) => l.name))");

/** The dedicated workers of the app's origin the browser lists now: their target ids and addresses. */
async function workersOf(b, origin) {
  const { targetInfos } = await b.cdp.send("Target.getTargets");
  return targetInfos
    .filter((t) => t.type === "worker" && t.url.startsWith(origin))
    .map((t) => ({ id: t.targetId, url: t.url }));
}

/** The other site: a page on another port of this machine (another origin), until `close`. */
async function elsewhere() {
  const server = createServer((_req, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end("<!doctype html><title>Elsewhere</title><p>Another site.</p>");
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  const url = `http://127.0.0.1:${String(server.address().port)}/`;
  return { url, close: () => new Promise((ok) => server.close(ok)) };
}

/** A finger's tap at `c` (its touchstart and touchend, no mouse). */
async function fingerTap(p, c) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: c.x, y: c.y }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** Starts phone instance `name` from Home by a finger: its card's Start tapped and the kept-state question (if asked)
 *  answered by a tap; returns once the phone is past its first step. */
async function startByFinger(p, name) {
  await showPhone(p, name);
  const before = (await state(p))?.phone.session ?? null;
  await fingerTap(p, await settledCentre(p, "button", `Start ${name}`));
  const asked = await until(
    async () => {
      const s = await state(p);
      if (s?.dialog === "kept") return "asked";
      return s?.phone.open ? "opening" : null;
    },
    60000,
    "the phone opening, or the question about its kept state",
  );
  if (asked === "asked") await fingerTap(p, await settledCentre(p, '[role="alertdialog"] button', "Keep it and start"));
  return untilMachine(
    p,
    (s) =>
      s?.phone.open && s.phone.session !== before && s.phone.state === "running" && s.phone.steps >= 1 ? s : null,
    "the phone running after its Start's tap",
  );
}

/** The phone of the page come back, running again by itself. */
const runsAgain = (p) =>
  untilMachine(
    p,
    (s) => (s?.phone.open && s.phone.state === "running" && s.phone.steps >= 1 ? s : null),
    "the phone running again by itself",
  );

/** A finger held on the drawn phone's key `name` until the machine has it down, then lifted until it is up. */
async function fingerOnKey(p, name) {
  const c = await keyCentre(p, name);
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: c.x, y: c.y }] });
  const down = await until(
    async () => {
      const s = await state(p);
      return s && isDown(s, name) ? true : null;
    },
    10000,
    `the ${name} down under the finger`,
  );
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await until(
    async () => {
      const s = await state(p);
      return s && !isDown(s, name) ? true : null;
    },
    10000,
    `the ${name} up`,
  );
  return down;
}

/** The notices that would say a phone's file was refused (another context holding it) or its state not kept. */
const REFUSED = /another tab|in use|can't be kept|could not be kept|not being kept|isn't kept/;

export function bfcacheScenes(h) {
  /** `bfcache-return` (`finger`: `bfcache-return-touch`). */
  async function leftAndBack(finger) {
    const t0 = Date.now();
    const phases = {};
    const mark = (name) => {
      phases[name] = Number(((Date.now() - t0) / 1000).toFixed(1));
    };
    const { b, p, errors } = await h.page({
      preload: `${TOASTS}\n${SHOWS}\n${NO_OFFER}`,
      viewport: finger ? PHONE : null,
    });
    const origin = new URL(h.at).origin;
    const other = await elsewhere();
    // Chrome's word on a return that did not come from its back-forward cache, the reasons with it
    const notUsed = [];
    // the requests held after Back (evidence only: `HOLD_RELOAD_MS`)
    const heldRequests = [];
    let holding = false;
    b.cdp.on((msg) => {
      if (msg.method === "Page.backForwardCacheNotUsed" && msg.sessionId === p.sessionId) notUsed.push(msg.params);
      if (msg.method === "Fetch.requestPaused" && msg.sessionId === p.sessionId) {
        const go = () => p.send("Fetch.continueRequest", { requestId: msg.params.requestId }).catch(() => {});
        if (!holding) {
          void go();
          return;
        }
        heldRequests.push(msg.params.request.url);
        setTimeout(go, HOLD_RELOAD_MS);
      }
    });
    try {
      const made = await h.importDie(p);
      const run = await powerOn(p, 1);
      const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;
      const folder = run.phone.folder.replace(/^this browser's /, "");
      const lock = `ngfxe-phone:${folder}`;
      mark("running");
      const n0 = (await state(p)).core.stats?.persists ?? 0;
      await until(
        async () => {
          const s = await state(p);
          return s?.phone.state === "running" && (s.core.stats?.persists ?? 0) > n0 ? s : null;
        },
        120000,
        "a commit of the running phone's state",
      );
      mark("committed");
      // the probe: a static file of the app's folder in a tab of its own (no app in it)
      const log = (l) => {
        if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
      };
      const probe = await openPage(b.cdp, new URL("LICENSE.txt", h.at).href, log);
      await until(
        async () => ((await probe.eval("document.readyState")) === "complete" ? true : null),
        30000,
        "the probe",
      );
      const lockRunning = await held(probe);
      const before = await committedIn(p, folder);
      const workersBefore = await workersOf(b, origin);
      // the page's comings and goings so far: what follows is the leaving and the return
      const shown = (await shows(p)).length;
      const note = await p.eval(NOTE);
      if (BUSY_MS > 0) {
        await p.eval(`addEventListener("beforeunload", () => {
          setTimeout(() => { const end = Date.now() + ${String(BUSY_MS)}; while (Date.now() < end); }, 0);
        }, { once: true })`);
      }
      // away: the tab sent to the other site
      await p.send("Page.navigate", { url: other.url });
      await until(
        async () => ((await p.eval("location.href").catch(() => null)) === other.url ? true : null),
        30000,
        "the other site",
      );
      mark("away");
      // while away: the lock let go (the left page's core ended), the folder as left
      const lockAway = await until(
        async () => {
          const names = await held(probe);
          return names.includes(lock) ? null : names;
        },
        15000,
        "the phone's lock let go while the page is away",
      ).catch(async () => held(probe));
      const away = await committedIn(probe, folder);
      const workersAway = await workersOf(b, origin);
      // evidence only (no row): the page's requests held after Back, its service worker bypassed if asked
      if (HOLD_RELOAD_MS > 0) {
        if (BYPASS_SW) {
          await p.send("Network.enable");
          await p.send("Network.setBypassServiceWorker", { bypass: true });
        }
        await p.send("Fetch.enable", {
          patterns: [{ urlPattern: `${origin}/*`, resourceType: "Document", requestStage: "Request" }],
        });
        holding = true;
      }
      // Back, the folder read once more just before it
      const still = await committedIn(probe, folder);
      const hist = await p.send("Page.getNavigationHistory");
      const back = hist.entries[hist.currentIndex - 1];
      await p.send("Page.navigateToHistoryEntry", { entryId: back.id });
      // the return settled: read in the document that showed last (after a return from the cache, once its reload has
      // shown), or as it stands past SETTLE_MS (a page back from the cache that never reloads is judged so)
      const settled = await until(
        async () => {
          const r = await showsNow(p, shown).catch(() => null);
          return r && returned(r) ? r : null;
        },
        SETTLE_MS,
        "the return settled",
      ).catch(async () => (await showsNow(p, shown).catch(() => null)) ?? { since: [], doc: null });
      holding = false;
      if (HOLD_RELOAD_MS > 0) await p.send("Fetch.disable").catch(() => {});
      // Home in that document: its own state, not what a page back from the cache left with
      const home = await until(
        async () => {
          const s = await state(p).catch(() => null);
          const doc = await p.eval("window.__shownDoc ?? null").catch(() => null);
          return s && doc === settled.doc && s.phase === "ready" && !s.model.scanning ? s : null;
        },
        120000,
        "Home in the page come back",
      );
      mark("back");
      const record = await shows(p);
      // how it came back: the leaving (kept in the cache: `pagehide` persisted), the return (from the cache: `pageshow`
      // persisted) and, after a return from the cache, the load app/leave.ts asks for (a reload's show)
      const since = settled.since;
      const kept = since[0]?.kind === "hide" && since[0].persisted;
      const restoredAt = since.findIndex((r) => r.kind === "show" && r.persisted);
      const loadedAgain =
        restoredAt >= 0 && since.slice(restoredAt + 1).some((r) => r.kind === "show" && r.nav === "reload");
      const how =
        restoredAt >= 0
          ? loadedAgain
            ? "from the back-forward cache, then loaded again (app/leave.ts)"
            : "from the back-forward cache, not loaded again"
          : kept
            ? "a plain load (kept in the back-forward cache, then put out of it)"
            : "a plain load (not kept in the back-forward cache)";
      // the page that was left said so, or its browser let it go before it was told: as closed by the browser, then
      const word = await p.eval(WORD);
      const told = note !== null && word?.id === note;
      const covered = await p.eval(`sessionStorage.getItem("ngfxe.test.shows.covered")`);
      // the tab's history as the leaving left it, the app's entry shown and put in its own place by the page's start
      const ownEntry = await p.eval("window.__ownEntry ?? null");
      const histBack = await p.send("Page.getNavigationHistory");
      const urls = (x) => JSON.stringify(x.entries.map((e) => e.url));
      const workersBack = await workersOf(b, origin);
      const listed = home.phones.find((x) => x.key === made.key);
      // where the browser had kept the page, or never told it, its phone runs again by itself, else it is powered on (by a
      // finger: the Start's tap); by a finger a key's tap follows
      const itself = !told || word.kept === true ? await runsAgain(p) : null;
      const after = await committedIn(p, folder);
      const wrote = itself === null ? 0 : ((await state(p)).core.stats?.persists ?? 0);
      const again = itself ?? (finger ? await startByFinger(p, name) : await powerOn(p, 1, name));
      mark("powered_on_again");
      const tapped = finger ? await fingerOnKey(p, "5") : null;
      const lockBack = await until(
        async () => {
          const names = await held(probe);
          return names.includes(lock) ? names : null;
        },
        15000,
        "the phone's lock held again",
      ).catch(async () => held(probe));
      const workersRunning = await workersOf(b, origin);
      const s = await state(p);
      const said = await toasts(p);
      await stop(p);
      await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
      mark("stopped");
      const closed = await committedIn(p, folder);
      const gone = (ws) => !ws.some((w) => workersBefore.some((x) => x.id === w.id));
      const checks = {
        // the folder's state as the leaving left it, whole: the newest record at the leaving or later, over the die
        committed_before: before.newest !== null && before.committed !== null,
        whole_away: away.committed !== null && away.newest !== null && away.newest >= before.newest,
        // as it was left (the listing writes the newest record into the die), until the phone that runs again commits
        never_older: after.committed !== null && (wrote > 0 || after.committed === away.committed),
        nothing_committed_away:
          still.committed === away.committed &&
          still.newest === away.newest &&
          (wrote > 0 || (after.newest ?? away.newest) <= away.newest),
        // the left page's worker gone while away and after, no more of them than it had; the core's files opened again,
        // none refused
        old_worker_gone:
          workersBefore.length > 0 &&
          gone(workersAway) &&
          gone(workersBack) &&
          gone(workersRunning) &&
          workersRunning.length <= workersBefore.length,
        listed_whole: listed !== undefined && listed.why === null,
        no_handle_refused:
          s.dialog !== "held" && (s.phone.status?.not_kept ?? "") === "" && !said.some((t) => REFUSED.test(t)),
        // back from the cache, loaded again as app/leave.ts asks (a plain load needs none); the lock: the page's while
        // it ran, let go while away, held again once it runs
        loaded_again_after_cache: restoredAt < 0 || loadedAgain,
        start_shown_after_cache: restoredAt < 0 || covered === "true",
        // the bar of WebKit ended by the start (app/loadBar.ts), at the same address, with nowhere new in the history
        own_entry_replaced: ownEntry !== null && ownEntry[0] === ownEntry[1] && ownEntry[2] === hist.entries.length,
        history_as_left: urls(histBack) === urls(hist) && histBack.currentIndex === hist.currentIndex - 1,
        noted_while_running: note !== null,
        lock_while_running: lockRunning.includes(lock),
        no_lock_away: !lockAway.includes(lock),
        lock_after: lockBack.includes(lock),
        powered_on: again.phone.state === "running",
        ...(finger ? { tap_after_return: tapped === true } : {}),
        closed_without_journal: closed.files["die.j0"] === null && closed.files["die.j1"] === null,
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        how,
        cache: { kept, told, restored: restoredAt >= 0, loaded_again: loadedAgain },
        returned: { doc: settled.doc, settled: returned(settled) },
        ...(HOLD_RELOAD_MS > 0 ? { hold: { ms: HOLD_RELOAD_MS, bypass_sw: BYPASS_SW, held: heldRequests } } : {}),
        not_restored: notUsed.map((n) => ({
          reasons: (n.notRestoredExplanations ?? []).map((e) => `${e.type}:${e.reason}`),
          tree: n.notRestoredExplanationsTree ? JSON.stringify(n.notRestoredExplanationsTree).slice(0, 2000) : null,
        })),
        probe: "a second tab on the app's LICENSE.txt asking navigator.locks.query()",
        record,
        phases,
        before: { newest: before.newest, records: before.records, committed: before.committed },
        away: { newest: away.newest, records: away.records, committed: away.committed },
        after: {
          newest: after.newest,
          records: after.records,
          committed: after.committed,
          by_itself: itself !== null,
          wrote,
        },
        workers: { before: workersBefore, away: workersAway, back: workersBack, running: workersRunning },
        locks: { running: lockRunning, away: lockAway, back: lockBack },
        said,
        errors,
      };
    } finally {
      await other.close();
      await b.close();
    }
  }

  return {
    "bfcache-return": () => leftAndBack(false),
    "bfcache-return-touch": () => leftAndBack(true),
  };
}
