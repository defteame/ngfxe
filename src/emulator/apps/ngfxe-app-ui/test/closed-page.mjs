// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scene of a page its browser closed while a phone ran (`Page.crash`: the page's process ends and the page
// is told nothing, as when a browser puts a tab away) and loaded again in the same tab: Home says so in one line, with
// the phone's Start, which starts it. The line isn't there in the load after the one that said it, nor after what the
// person or the app did: a second tab beside the one whose phone runs, a reload, the app's own reload (as its update
// makes it), the app's address opened anew in that tab, the tab closed and opened again.
//
// The page, the die's phone and the address are the harness's (`h`); the driving is drive.mjs's. `shots`: a folder for
// pictures of the line, at a desktop's and a phone's size.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { powerOn, pressTaken, startTaken, state, untilMachine } from "./drive.mjs";

/** The line's words, its buttons' names, whether it keeps to the window, and how it stands to the card below it (the
 *  boxes' and the icons' left edges, the gap between them, px); null where Home shows none. */
const LINE = `(() => {
  const e = document.querySelector("[data-closed-page]");
  if (!e) return null;
  const r = e.getBoundingClientRect();
  return {
    words: e.querySelector("[data-words]")?.textContent ?? "",
    buttons: [...e.querySelectorAll("button")].map((x) => x.getAttribute("aria-label") ?? x.textContent),
    within: r.left >= 0 && r.right <= innerWidth && e.scrollWidth <= e.clientWidth,
    below: ((c) => c && {
      left: c.getBoundingClientRect().left - r.left,
      icon: c.querySelector("svg").getBoundingClientRect().left - e.querySelector("svg").getBoundingClientRect().left,
      gap: Math.round(c.getBoundingClientRect().top - r.bottom),
    })(e.nextElementSibling),
  };
})()`;

/** How long Home is watched for a line that must not come, ms: past the wait for the closed page's lock. */
const NONE_MS = 7000;

/** What `js` gives in the page, or null: a page whose process has ended answers nothing at all. */
const asked = (p, js) => Promise.race([p.eval(js).catch(() => null), sleep(5000).then(() => null)]);

/** The page's process ended: the page is told nothing. */
const close = (p) => Promise.race([p.send("Page.crash").catch(() => {}), sleep(3000)]);

/** The page loaded again in its tab (`load`: reloaded), Home ready in the new document. */
async function again(p, load = () => p.send("Page.reload")) {
  await asked(p, "window.__before = true");
  await load();
  return until(
    async () => {
      const s = await asked(p, "window.__before === true ? null : window.__ngfxe?.state() ?? null");
      return s && s.phase === "ready" && !s.model.scanning ? s : null;
    },
    120000,
    "Home in the page loaded again",
  );
}

export async function closedPage(h) {
  const { b, p, errors } = await h.page();
  try {
    const made = await h.importDie(p);
    await powerOn(p, 1);
    const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;

    // the page's process ended, its tab loaded again
    await close(p);
    await again(p);
    const said = await until(() => p.eval(LINE), 30000, "the line of the closed page");
    for (const [label, m] of Object.entries(
      h.shots ? { desktop: { width: 1440, height: 900 }, phone: { width: 390, height: 844 } } : {},
    )) {
      await p.send("Emulation.setDeviceMetricsOverride", {
        ...m,
        deviceScaleFactor: label === "phone" ? 3 : 1,
        mobile: label === "phone",
      });
      await sleep(1000);
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(h.shots, `closed-page-${label}.png`), Buffer.from(data, "base64"));
    }
    if (h.shots) await p.send("Emulation.clearDeviceMetricsOverride");

    // said once: the next load says nothing
    await again(p);
    await sleep(NONE_MS);
    const twice = await p.eval(LINE);

    // closed once more, and the phone started by the line's button
    await powerOn(p, 1, name);
    await close(p);
    await again(p);
    await until(() => p.eval(LINE), 30000, "the line of the page closed again");
    await pressTaken(p, "[data-closed-page] button", `Start ${name}`, { what: "the line's Start", taken: startTaken });
    const run = await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.steps >= 1 ? s : null),
      "the phone started from the line",
    );

    // a second tab, opened from the one whose phone runs: it has a copy of that tab's storage
    await p.send("Runtime.evaluate", { expression: "window.__second = open(location.href), 0", userGesture: true });
    await until(
      () => p.eval("window.__second?.__ngfxe?.state().phase === 'ready' || null"),
      120000,
      "Home in the second tab",
    );
    await sleep(NONE_MS);
    const second = await p.eval(LINE.replaceAll("document", "window.__second.document"));
    const stillRuns = (await state(p)).phone.state === "running";
    await p.eval("window.__second.close()");

    // a reload the person asks for, with the phone running
    await again(p);
    await sleep(NONE_MS);
    const reloaded = await p.eval(LINE);

    // the page's own reload
    await powerOn(p, 1, name);
    await again(p, () => p.eval("location.reload()"));
    await sleep(NONE_MS);
    const updated = await p.eval(LINE);

    // the app's address opened anew
    await powerOn(p, 1, name);
    const url = await p.eval("location.origin + location.pathname + '?anew=1'");
    await again(p, () => p.send("Page.navigate", { url }));
    await sleep(NONE_MS);
    const anew = await p.eval(LINE);

    // the tab closed, and opened again with what it kept, as a browser gives a closed tab back
    await powerOn(p, 1, name);
    const kept = await p.eval("JSON.stringify([{ ...sessionStorage }, history.state])");
    await p.send("Page.close");
    const q = await openPage(b.cdp, new URL("LICENSE.txt", url).href);
    await until(() => asked(q, "location.pathname.endsWith('LICENSE.txt') || null"), 30000, "the new tab");
    await q.eval(`(([tab, state]) => {
      for (const [k, v] of Object.entries(tab)) sessionStorage.setItem(k, v);
      history.replaceState(state, "", ${JSON.stringify(new URL("?again=1", url).href)});
    })(${kept})`);
    await again(q);
    const found = await asked(q, "performance.getEntriesByType('navigation')[0].type");
    await sleep(NONE_MS);
    const closed = await q.eval(LINE);

    const checks = {
      said: said.words === `The browser closed this page while ${name} was running.`,
      offers_start: said.buttons[0] === `Start ${name}` && said.buttons[1] === "Dismiss",
      within_the_page: said.within,
      said_once: twice === null,
      starts_the_phone: run.phone.state === "running",
      as_the_card_below_it: said.below?.left === 0 && said.below.icon === 0 && said.below.gap === 12,
      not_in_a_second_tab: second === null && stillRuns,
      not_after_a_reload: reloaded === null,
      not_after_the_app_s_own_reload: updated === null,
      not_with_the_address_opened_anew: anew === null,
      not_in_a_tab_closed_and_opened_again: closed === null && found === "reload",
      no_errors: errors.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      said,
      twice,
      second,
      reloaded,
      updated,
      anew,
      closed,
      errors,
    };
  } finally {
    await b.close();
  }
}
