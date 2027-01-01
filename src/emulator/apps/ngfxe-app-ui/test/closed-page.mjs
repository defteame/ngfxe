// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scene of a page its browser closed while a phone ran (`Page.crash`: the page's process ends and the page
// is told nothing, as when a browser puts a tab away) and loaded again in the same tab: the phone runs again by itself,
// from its memory, at Fit though it was shown larger. Words clear of the phone say so and go by themselves, and the
// phone neither moves nor changes its size for them: on a computer in the status bar, on a phone in its bar, and on its
// side beside the phone. Closed again soon after, Home says so in one line, with the phone's Start, which starts it. The
// line isn't there in the load after the one that said it. Neither comes after what the person or the app did: a second
// tab beside the one whose phone runs, a reload, the app's own reload (as its update makes it), the app's address opened
// anew in that tab, the tab closed and opened again.
//
// The page, the die's phone and the address are the harness's (`h`); the driving is drive.mjs's. `shots`: a folder for
// pictures of the words and of the line, at a desktop's and a phone's size.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { powerOn, pressTaken, sizeStep, startTaken, state, untilMachine } from "./drive.mjs";

/** The line's words, its buttons' names, whether it keeps to the window and all it draws to it (`px`: its edges, the
 *  window's width, the edges of what it draws: its lines of words, its Start and its icons; the room for a finger around
 *  the × may reach past it), and how it stands to the card below it (the boxes' and the icons' left edges, the gap
 *  between them, px); null where Home shows none. */
const LINE = `(() => {
  const e = document.querySelector("[data-closed-page]");
  if (!e) return null;
  const r = e.getBoundingClientRect();
  const words = document.createRange();
  words.selectNodeContents(e.querySelector("[data-words]") ?? e);
  const drawn = [words, ...e.querySelectorAll("button:not([aria-label^='Close ']), svg")].flatMap((x) => [...x.getClientRects()]);
  const [left, right] = [Math.min(...drawn.map((x) => x.left)), Math.max(...drawn.map((x) => x.right))];
  return {
    words: e.querySelector("[data-words]")?.textContent ?? "",
    buttons: [...e.querySelectorAll("button")].map((x) => x.getAttribute("aria-label") ?? x.textContent),
    within: r.left >= 0 && r.right <= innerWidth && left >= r.left && right <= r.right,
    px: [r.left, r.right, innerWidth, left, right],
    below: ((c) => c && {
      left: c.getBoundingClientRect().left - r.left,
      icon: c.querySelector("svg").getBoundingClientRect().left - e.querySelector("svg").getBoundingClientRect().left,
      gap: Math.round(c.getBoundingClientRect().top - r.bottom),
    })(e.nextElementSibling),
  };
})()`;

/** What the page says of a phone that it started again, and in a phone's bar (src/model/status/status.ts). */
const CAME_BACK = "The browser closed the page. The phone started again.";
const CAME_BACK_SHORT = "The phone started again.";

/** The windows a phone comes back in, each with those words and their place in it (`WATCH`): a computer's, and an
 *  iPhone's page upright and on its side. */
const WINDOWS = {
  desktop: { at: "status", says: CAME_BACK, view: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false } },
  phone: { at: "bar", says: CAME_BACK_SHORT, view: { width: 430, height: 751, deviceScaleFactor: 3, mobile: true } },
  turned: { at: "beside", says: CAME_BACK, view: { width: 805, height: 368, deviceScaleFactor: 3, mobile: true } },
};

/** Watches a page from its first frame: the phone's box and those words, each time either changes (`__stood`). `at`:
 *  where the words stand; `whole`: none of them is cut; `on`: they lie on what the stage shows of the phone. */
const WATCH = `(() => {
  const stood = (window.__stood = []);
  // its lines as laid out, also those that are cut off
  const linesOf = (e) => {
    const all = document.createRange();
    all.selectNodeContents(e);
    return [...all.getClientRects()];
  };
  const look = () => {
    requestAnimationFrame(look);
    const phone = document.querySelector("[data-phone-keys]")?.getBoundingClientRect();
    if (!phone) return;
    const said = [...document.querySelectorAll('[data-hint="back"], [data-hint-words]')].find(
      (e) => ${JSON.stringify([CAME_BACK, CAME_BACK_SHORT])}.includes(e.textContent),
    );
    const r = said?.getBoundingClientRect();
    const stage = document.querySelector("[data-phone-scroll]")?.getBoundingClientRect() ?? phone;
    const foot = Math.min(phone.bottom, stage.bottom);
    const now = {
      box: [phone.left, phone.top, phone.width, phone.height].map((x) => Math.round(x * 10) / 10),
      words: r
        ? {
            says: said.textContent,
            at: said.matches("[data-hint-words]") ? "status" : said.closest("[data-status-line]") ? "bar" : "beside",
            whole: linesOf(said).every((l) => l.right <= r.right + 1 && (l.top + l.bottom) / 2 < r.bottom),
            on: r.left < phone.right && r.right > phone.left && r.top < foot && r.bottom > phone.top,
          }
        : null,
    };
    if (JSON.stringify(now) !== JSON.stringify(stood.at(-1))) stood.push(now);
  };
  look();
})()`;

/** How long Home is watched for a line or a phone that must not come, ms: past the wait for the closed page's lock. */
const NONE_MS = 7000;

/** What `js` gives in the page, or null: a page whose process has ended answers nothing at all. */
const asked = (p, js) => Promise.race([p.eval(js).catch(() => null), sleep(5000).then(() => null)]);

/** The page's process ended: the page is told nothing. */
const close = (p) => Promise.race([p.send("Page.crash").catch(() => {}), sleep(3000)]);

/** The page loaded again in its tab (`load`: reloaded), its library read in the new document. */
async function again(p, load = () => p.send("Page.reload")) {
  await asked(p, "window.__before = true");
  await load();
  return until(
    async () => {
      const s = await asked(p, "window.__before === true ? null : window.__ngfxe?.state() ?? null");
      return s && s.phase === "ready" && !s.model.scanning ? s : null;
    },
    120000,
    "the page loaded again",
  );
}

/** What stands after a load where nothing should come: Home's line, or a phone that runs; null: neither. */
async function nothing(p) {
  await sleep(NONE_MS);
  return (await p.eval(LINE)) ?? ((await state(p)).phone.open ? "a phone runs" : null);
}

/** The page's process ended and its tab loaded again: the phone running again, by itself. */
async function comesBack(p) {
  await close(p);
  await again(p);
  return untilMachine(
    p,
    (s) => (s?.phone.open && s.phone.state === "running" && s.phone.steps >= 1 ? s : null),
    "the phone back by itself",
  );
}

/** The same in the window `name` (`WINDOWS`), watched until the words have come and gone: the phone's key, and its box
 *  before, under and after the words. */
async function comesBackIn(p, name, shots) {
  await seenIn(p, name);
  const { identifier } = await p.send("Page.addScriptToEvaluateOnNewDocument", { source: WATCH });
  const { key } = (await comesBack(p)).phone;
  const stood = () => p.eval("window.__stood");
  await until(async () => (await stood()).some((s) => s.words) || null, 5000, `the words in the window ${name}`).catch(
    () => null,
  );
  if (shots) {
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `closed-page-back-${name}.png`), Buffer.from(data, "base64"));
  }
  const gone = await until(
    async () => ((all) => (all.some((s) => s.words) && all.at(-1).words === null) || null)(await stood()),
    10000,
    `the words gone in the window ${name}`,
  ).catch(() => false);
  await sleep(500);
  const all = await stood();
  const [first, last] = [all.findIndex((s) => s.words), all.findLastIndex((s) => s.words)];
  await p.send("Page.removeScriptToEvaluateOnNewDocument", { identifier });
  await seenIn(p, null);
  const said = all.slice(first, last + 1);
  return {
    key,
    gone,
    words: said.at(-1)?.words ?? null,
    before: all[first - 1]?.box ?? null,
    during: said.map((s) => s.box),
    after: all.slice(last + 1).map((s) => s.box),
  };
}

/** Whether the words of the window `name` stood where they belong, all of them, clear of the phone. */
const wellSaid = (name, { words }) =>
  words?.at === WINDOWS[name].at && words.says === WINDOWS[name].says && words.whole && !words.on;

/** Whether the phone stood in one box before, under and after them. */
const stoodStill = ({ before, during, after }) =>
  after.length > 0 && new Set([...(before ? [before] : []), ...during, ...after].map(String)).size === 1;

/** The same too soon after the page started the phone by itself: Home's line. */
async function endsAgain(p) {
  await close(p);
  await again(p);
  return until(() => p.eval(LINE), 30000, "the line of the closed page");
}

/** The page in the window `name` (`WINDOWS`), a finger its pointer on a phone; null: in its own again. */
async function seenIn(p, name) {
  const view = WINDOWS[name]?.view ?? null;
  await p.send("Emulation.setTouchEmulationEnabled", { enabled: view?.mobile === true, maxTouchPoints: 5 });
  if (view === null) await p.send("Emulation.clearDeviceMetricsOverride");
  else await p.send("Emulation.setDeviceMetricsOverride", view);
}

/** Pictures of the page in each of the windows: `closed-page-NAME-desktop.png`, `-phone.png` and `-turned.png`. */
async function shoot(p, shots, name) {
  for (const label of Object.keys(WINDOWS)) {
    await seenIn(p, label);
    await sleep(800);
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `closed-page-${name}-${label}.png`), Buffer.from(data, "base64"));
  }
  await seenIn(p, null);
}

export async function closedPage(h) {
  const { b, p, errors } = await h.page();
  try {
    const made = await h.importDie(p);
    await powerOn(p, 1);
    const name = (await state(p)).phones.find((x) => x.key === made.key)?.name;
    await sizeStep(p, "Larger");
    const large = await until(
      async () => ((size) => (size === "fit" ? null : size))((await state(p)).phone.size),
      10000,
      "the phone a size larger",
    );
    // its memory written once more, as every few seconds
    const { persists } = (await state(p)).core.stats;
    await until(async () => (await state(p)).core.stats.persists > persists || null, 60000, "its memory saved");

    const desktop = await comesBackIn(p, "desktop", h.shots);
    const { size } = (await state(p)).phone;
    const said = await endsAgain(p);
    if (h.shots) await shoot(p, h.shots, "line");

    // said once: the next load says nothing, and starts nothing
    await again(p);
    const twice = await nothing(p);

    // started by the person, it comes back by itself once more; then the line's button starts it
    await powerOn(p, 1, name);
    const phone = await comesBackIn(p, "phone", h.shots);
    await endsAgain(p);
    await pressTaken(p, "[data-closed-page] button", `Start ${name}`, { what: "the line's Start", taken: startTaken });
    const run = await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.steps >= 1 ? s : null),
      "the phone started from the line",
    );
    const turned = await comesBackIn(p, "turned", h.shots);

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
    const reloaded = await nothing(p);

    // the page's own reload
    await powerOn(p, 1, name);
    await again(p, () => p.eval("location.reload()"));
    const updated = await nothing(p);

    // the app's address opened anew
    await powerOn(p, 1, name);
    const url = await p.eval("location.origin + location.pathname + '?anew=1'");
    await again(p, () => p.send("Page.navigate", { url }));
    const anew = await nothing(p);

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
    const closed = await nothing(q);

    const checks = {
      comes_back: desktop.key === made.key,
      comes_back_after_a_person_s_start: phone.key === made.key && turned.key === made.key,
      at_fit: large !== "fit" && size === "fit",
      says_so_in_the_status_bar: wellSaid("desktop", desktop),
      says_so_in_a_phone_s_bar: wellSaid("phone", phone),
      says_so_beside_the_phone_on_its_side: wellSaid("turned", turned),
      says_it_for_a_moment: desktop.gone && phone.gone && turned.gone,
      the_phone_stands_still: [desktop, phone, turned].every(stoodStill),
      said: said.words === `The browser closed this page while ${name} was running.`,
      offers_start: said.buttons[0] === `Start ${name}` && said.buttons[1] === `Close the note about ${name}`,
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
      came: { desktop, phone, turned },
      sizes: [large, size],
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
