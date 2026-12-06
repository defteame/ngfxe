// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `diag` scene, a development build's diagnostics: the development shape's page
// (`cargo xtask web --themes all`) served with an environment naming diagnostics and a relay whose gateway takes them
// (web_app.rs's row: `ngfxe-gateway` with `NGFXE_GW_DIAG=on`), on the demo core. The collector's script is beside the
// page and its mark sits in Home's bottom bar, in the bar's flow; its start and a beat reach the gateway's
// `/api/diag/v1` (read from the page's requests). Then the page's process ends (`Page.crash`, as iOS ends a tab) and
// the app opens again in the same browser: the earlier visit's unclean end is sent once, with that visit's session and
// last beat. Then the page is left cleanly (hidden, as a closed tab is) and opened again: no unclean end. The pages are
// the harness's (`h.page`) and the DevTools' own.
import { openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";

/** The gateway's path for the collector's batches (`src/diag/wire.ts`'s, from the gateway's contract). */
const DIAG_PATH = "/api/diag/v1";
/** Where the collector keeps a visit's last beat until its page is hidden (`src/diag/unclean.ts`'s). */
const LIVE_KEY = "ngfxe.diag.live";
/** A beat's period, ms (`src/diag/collector.ts`'s), and how long the scene waits for one. */
const BEAT_MS = 10_000;
const BEAT_WAIT_MS = 3 * BEAT_MS;

/** The scenes, over the harness's `h`. */
export function diagScenes(h) {
  return { test_diag: () => diagScene(h) };
}

/** Each batch the page (the session `sessionId`) sends to the diagnostics' path, as its body says, into `into`: from
 *  the moment this is called (the DevTools' Network domain, on that page). */
async function batchesOf(b, p, into) {
  b.cdp.on((msg) => {
    if (msg.method !== "Network.requestWillBeSent" || msg.sessionId !== p.sessionId) return;
    const r = msg.params.request;
    if (r.method !== "POST" || !new URL(r.url).pathname.endsWith(DIAG_PATH)) return;
    const take = (text) => {
      try {
        into.push(JSON.parse(text));
      } catch {
        into.push({ unreadable: text.slice(0, 200) });
      }
    };
    if (typeof r.postData === "string") take(r.postData);
    else
      p.send("Network.getRequestPostData", { requestId: msg.params.requestId })
        .then((d) => take(d.postData))
        .catch(() => into.push({ unreadable: "no body" }));
  });
  await p.send("Network.enable");
}

/** The events of `batches`, each with its batch's session. */
const eventsOf = (batches) => batches.flatMap((x) => (x.events ?? []).map((e) => ({ ...e, session: x.session })));

/** A new page of the browser `b` at `url`, its batches gathered into `into` from its first request on. */
async function reopen(b, url, into, log) {
  const p = await openPage(b.cdp, "about:blank", log);
  await batchesOf(b, p, into);
  await p.send("Page.navigate", { url });
  await until(() => p.eval("!!(window.__ngfxe && window.__ngfxe.state())"), 60000, "the app opened again");
  return p;
}

async function diagScene({ page }) {
  const { b, p, errors } = await page();
  const logs = [];
  const log = (l) => {
    logs.push(l);
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
  };
  try {
    const url = await p.eval("location.href");
    // the first visit: the collector beside the page, its mark, its start and a beat
    const first = [];
    await batchesOf(b, p, first);
    // the page's requests are read from now on; its start is sent once the collector has read the environment, so the
    // page is loaded again with the reading on
    await p.send("Page.reload", { ignoreCache: true });
    await until(() => p.eval("!!(window.__ngfxe && window.__ngfxe.state())"), 60000, "the app loaded again");
    const script = await p.eval(`!!document.querySelector('script[src*="diag/collector."]')`);
    const mark = await until(() => p.eval(`!!document.getElementById("ngfxe-diag-mark")`), 15000, "the mark");
    // in the page's bottom bar, in its flow, not over it
    const markIn = await until(
      () =>
        p.eval(`(() => {
          const m = document.getElementById("ngfxe-diag-mark");
          if (m?.closest("[data-diag-slot]")?.closest("footer")) return "bar";
          return m?.parentElement === document.body ? "corner" : null;
        })()`),
      15000,
      "the mark placed",
    );
    await until(() => eventsOf(first).some((e) => e.kind === "start"), 15000, "the start sent");
    await until(() => eventsOf(first).some((e) => e.kind === "beat"), BEAT_WAIT_MS, "a beat sent");
    const beat = eventsOf(first).find((e) => e.kind === "beat");
    const session = beat.session;
    // the beat kept for an unclean end, then the page's process ended
    const kept = await until(
      () => p.eval(`localStorage.getItem(${JSON.stringify(LIVE_KEY)}) !== null`),
      5000,
      "the beat kept",
    );
    await sleep(1500);
    await Promise.race([p.send("Page.crash").catch(() => {}), sleep(3000)]);
    // the app opened again in the same browser: the earlier visit's unclean end, once
    const second = [];
    const p2 = await reopen(b, url, second, log);
    await until(() => eventsOf(second).some((e) => e.kind === "start"), 15000, "the second visit's start");
    await until(() => eventsOf(second).some((e) => e.kind === "unclean"), 15000, "the unclean end sent");
    // one more beat, by which a second report of the same end would have been sent
    await until(() => eventsOf(second).some((e) => e.kind === "beat"), BEAT_WAIT_MS, "the second visit's beat");
    const unclean = eventsOf(second).filter((e) => e.kind === "unclean");
    const secondSession = eventsOf(second).find((e) => e.kind === "start")?.session ?? null;
    // left cleanly (hidden, as a closed tab is), then opened again: nothing unclean
    await p2.send("Page.navigate", { url: "about:blank" });
    await sleep(1000);
    const third = [];
    const p3 = await reopen(b, url, third, log);
    await until(() => eventsOf(third).some((e) => e.kind === "start"), 15000, "the third visit's start");
    await sleep(3000);
    const uncleanAfterClean = eventsOf(third).filter((e) => e.kind === "unclean").length;
    await p3.send("Page.navigate", { url: "about:blank" });
    const est = beat.est ?? null;
    const lines = {
      script,
      mark: mark === true,
      markInBar: markIn === "bar",
      start: eventsOf(first).some((e) => e.kind === "start" && e.session === session),
      beat: est !== null && typeof est.layers === "number" && typeof beat.cost_us === "number",
      kept: kept === true,
      uncleanOnce: unclean.length === 1 && unclean[0].session === secondSession,
      uncleanOfTheEndedVisit:
        unclean.length === 1 && unclean[0].prev_session === session && typeof unclean[0].last === "object",
      cleanEndNone: uncleanAfterClean === 0,
      unreadable: [...first, ...second, ...third].every((x) => x.unreadable === undefined),
      errors: errors.length === 0,
    };
    return {
      ok: Object.values(lines).every(Boolean),
      lines,
      sessions: { first: session, second: secondSession },
      sent: {
        first: eventsOf(first).map((e) => e.kind),
        second: eventsOf(second).map((e) => e.kind),
        third: eventsOf(third).map((e) => e.kind),
      },
      beat: { est, cost_us: beat.cost_us ?? null, lights_lit: beat.lights_lit ?? null },
      errors,
    };
  } finally {
    await b.close();
  }
}
