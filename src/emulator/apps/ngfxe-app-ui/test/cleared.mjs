// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `cleared-stop` and `cleared-taken` scenes: the browser deletes the site's files while a phone runs from
// them, as Chrome does on a full disk or when a person clears the site's data (the DevTools' own deletion here). The
// phone goes on past its next saves and its page says that its state is not kept; then its *Stop* brings Home and is
// done with the phone's files, or another page, which had asked for the phone before, takes it over: the first page's
// phone stops, says so and lets the phone go, and the other's start ends. Either way Home names the phone whose files
// are gone, over a reload too, until its note is closed. Chrome never comes back from closing a file it has deleted, so
// a phone that closed one would stand still for good, and a stop that closed one would never be done. The page and the
// die's phone are the harness's (`h`); the driving is drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, powerOn, pressTaken, showPhone, startTaken, state, stop } from "./drive.mjs";
import { committed, openApp, TOASTS, toasts } from "./owner.mjs";

/** How long the phone runs before the deletion, ms of its own time. */
const RUNS_MS = 20_000;
/** How long the phone is watched after the deletion: three of its saves, ms. */
const WATCHED_MS = 35_000;
/** How long its time may stand at most, on any computer, ms. */
const STANDS_MS = 15_000;
/** How long the end of the other page's start is watched, ms. */
const ENDS_MS = 3_000;
/** How long a stopped phone may take to be done with its files, on any computer, ms. */
const CLOSES_MS = 60_000;

/** What a site keeps as files, which is what Chrome deletes when the disk is full: not its `localStorage`. */
const FILES = "file_systems,indexeddb,cache_storage";

/** Home's note of the phones whose files the browser deleted; none: null. */
const goneNote = (p) => p.eval(`document.querySelector("[data-gone-phones] [data-words]")?.textContent ?? null`);

/** The page `p` loaded again, its phones listed: Home's note then, and once it is closed and the page loaded again. */
async function reloaded(p) {
  const home = async () => {
    await p.reload();
    const ready = async () => {
      const s = await state(p);
      return s?.phase === "ready" && !s.model.scanning ? true : null;
    };
    await until(ready, 120_000, "Home after the reload");
    await sleep(1000);
    return goneNote(p);
  };
  const again = await home();
  if (again === null) return { again, closed: null };
  await click(p, "[data-gone-phones] button", "Close the note about the deleted phones");
  return { again, closed: await home() };
}

/** Who holds the lock of the phone `key` now, which its page's core lets go once it is done with the phone's files; none:
 *  `null`. */
const holder = (p, key) =>
  p.eval(`navigator.locks.query().then(({ held }) =>
    held.find((l) => l.name === ${JSON.stringify(key.replace("phone:", "ngfxe-phone:phones/"))})?.clientId ?? null)`);

/** The longest a page's phone stood in `ms`, and what its time went on by, ms. */
async function watched(p, ms) {
  const from = Date.now();
  const first = (await state(p))?.phone.guest_ms ?? 0;
  let [last, since, stood] = [first, from, 0];
  while (Date.now() < from + ms) {
    await sleep(500);
    const now = (await state(p))?.phone.guest_ms ?? last;
    if (now !== last) [last, since] = [now, Date.now()];
    stood = Math.max(stood, Date.now() - since);
  }
  return { stood, went_on: Math.round(last - first) };
}

export function clearedScenes(h) {
  async function cleared(then) {
    const { b, p: a, errors } = await h.page({ preload: TOASTS });
    try {
      const made = await h.importDie(a);
      await powerOn(a, 1);
      await committed(a);
      await until(async () => ((await state(a))?.phone.guest_ms > RUNS_MS ? true : null), 300_000, "the phone running");
      // the page that takes the phone over asked for it before the deletion
      const pb = then === "taken" ? await openApp(b, h.at, []) : null;
      if (pb !== null) {
        await showPhone(pb, made.name);
        await pressTaken(pb, "button", `Start ${made.name}`, {
          what: `${made.name}'s Start`,
          taken: startTaken,
          refusal: true,
        });
        await until(async () => ((await state(pb))?.dialog === "held" ? true : null), 30000, "B asked");
      }
      await (pb ?? a).send("Page.bringToFront");
      const owner = await holder(a, made.key);
      await a.send("Storage.clearDataForOrigin", { origin: new URL(h.at).origin, storageTypes: FILES });
      const ran = pb === null ? await watched(a, WATCHED_MS) : null;
      const said = await toasts(a);
      const marked = await a.eval(`document.querySelector("[data-not-kept]") !== null`);
      let after = null;
      if (pb === null) {
        const t0 = Date.now();
        await stop(a);
        after = { home_ms: Date.now() - t0 };
        // the core has closed the phone's files once the page no longer says "Closing"
        const closed = async () => ((await state(a))?.closing === false ? true : null);
        after.closed = await until(closed, CLOSES_MS, "the phone's files closed").catch(() => false);
        after.closed_ms = Date.now() - t0;
        // what Home shows then: the list read anew, and the line of the stop
        await sleep(3000);
        const home = await state(a);
        after.home = { listed: home.phones.map((x) => x.name), message: home.message ?? null, note: await goneNote(a) };
        after.reloaded = await reloaded(a);
      } else {
        const t0 = Date.now();
        await pressTaken(pb, "[data-held-ask] button", "Take it over here", {
          what: "Take it over here",
          taken: (s) => s?.dialog !== "held" || null,
        });
        await until(async () => ((await state(a))?.phone.open === false ? true : null), 30000, "A's phone stopped");
        after = { a_stopped_ms: Date.now() - t0 };
        const free = async () => ((await holder(a, made.key)) === owner ? null : true);
        after.let_go = await until(free, CLOSES_MS, "the phone let go by A").catch(() => false);
        after.let_go_ms = Date.now() - t0;
        // B's start ends too: in Home, since the phone's files are gone, or in its core's words. An end is one that stays
        let since = Date.now();
        let was = "";
        const end = await until(
          async () => {
            const s = await state(pb);
            const ended = s?.phone.open ? /^(running|failed)/.test(s.phone.state) : !s?.starting && !s?.dialog;
            const now = ended ? `${s.phone.state ?? "Home"}` : "";
            if (now !== was) [was, since] = [now, Date.now()];
            return now !== "" && Date.now() - since > ENDS_MS ? s : null;
          },
          60000,
          "the end of B's start",
        );
        after.b = { ended_ms: since - t0, state: was, listed: end.phones.map((x) => x.name), said: await toasts(pb) };
        after.b.note = await goneNote(pb);
      }
      const checks = {
        goes_on: ran === null || (ran.stood < STANDS_MS && ran.went_on > 0),
        said: ran === null || said.some((t) => /could not be kept|deleted this phone's files/.test(t)),
        closed: pb === null ? after.closed : owner !== null && after.let_go,
        b_ended: pb === null || !/^running/.test(after.b.state),
        named: (pb === null ? after.home.note : after.b.note)?.startsWith(
          `The browser deleted the files of ${made.name}. `,
        ),
        named_until_closed: pb !== null || (after.reloaded.again === after.home.note && after.reloaded.closed === null),
        a_told: pb === null || (await toasts(a)).some((t) => /taken over in another tab/.test(t)),
      };
      return { ok: Object.values(checks).every(Boolean), then, checks, ran, marked, after, said, errors };
    } finally {
      await b.close();
    }
  }
  return { "cleared-stop": () => cleared("stop"), "cleared-taken": () => cleared("taken") };
}
