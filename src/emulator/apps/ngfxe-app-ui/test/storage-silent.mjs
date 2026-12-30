// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scene of a browser's database that answers nothing (as WebKit's may, for good, after a page went while its
// requests were under way): a transaction the page itself holds open keeps everything asked after it waiting. With the
// phones kept there (`?store=idb`), a phone's Start and the page's own start say what helps once nothing was answered
// for 15 seconds, and go on by themselves when the answer comes after all; a phone that runs is said not to be saved
// meanwhile. Home says it at its foot, in sight wherever the page is scrolled to, and nothing on it moves or is covered
// as the words come and go. With the phones kept in files, as nearly every browser keeps them, the same database held
// says nothing: the page starts, and the phone runs.
//
// A phone's Start says it in one of two places, by its DSP: with the phone, which opens at once; or on Home, where the
// phone's DSP is not the page's (`apart`), since the core's other module has to open the same database first. The test
// runs a phone of each kind.
//
// The page, the die's phone and the address are the harness's (`h`); the driving is drive.mjs's. `shots`: a folder for
// pictures of the line, at each of `WINDOWS`.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { powerOn, pressTaken, showPhone, startTaken, state, untilMachine } from "./drive.mjs";

const WORDS = "The browser's storage doesn't answer. Close this tab, then open ngfxe in a new one.";
const UNSAVED =
  "The browser's storage doesn't answer, so this phone isn't being saved. Close this tab, then open ngfxe in a new one.";

/** The windows the words are looked at in: a desktop's, a phone's, a small phone's, and a phone turned on its side. */
const WINDOWS = { desktop: [1280, 800, 1], phone: [390, 844, 3], small: [360, 800, 3], turned: [844, 390, 3] };

/** Holds the page's database: a transaction over its files that always has a request under way, until `__free()`
 *  (`__held` from its first answer until then). And counts what the page shows of a silent storage (`__lines`). */
const HOLD = `(() => {
  if (!location.protocol.startsWith("http") || window.__held) return;
  let on = true;
  window.__free = () => { on = window.__held = false; };
  const open = indexedDB.open("ngfxe", 1);
  open.onupgradeneeded = () => open.result.createObjectStore("files");
  open.onsuccess = () => {
    const files = open.result.transaction("files", "readwrite").objectStore("files");
    const next = () => {
      if (on) files.get("-").onsuccess = next;
      else open.result.close();
    };
    files.get("-").onsuccess = () => { window.__held = on; next(); };
  };
  if (window.__lines !== undefined) return;
  window.__lines = 0;
  new MutationObserver((seen) => {
    for (const m of seen)
      for (const n of m.addedNodes) if (n.textContent?.includes("storage doesn't answer")) window.__lines++;
  }).observe(document, { childList: true, subtree: true });
})()`;

/** Whether the page's database answers a read within two seconds. */
const ANSWERS = `new Promise((ok) => {
  const open = indexedDB.open("ngfxe", 1);
  open.onsuccess = () => {
    open.result.transaction("files").objectStore("files").get("-").onsuccess = () => ok(true);
  };
  setTimeout(() => ok(false), 2000);
})`;

/** The line as the page shows it: its words, whether it is the phone's (in the strip at its stage's foot) and keeps to
 *  the window; null for none. */
const LINE = `(() => {
  const e = document.querySelector("[data-storage-silent]");
  if (!e) return null;
  const r = e.getBoundingClientRect();
  return {
    words: e.textContent.trim(),
    phone: e.closest("[data-stage-area]") !== null,
    within: r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight,
    starting: document.body.textContent.includes("Starting the emulator"),
  };
})()`;

/** Home scrolled to its end: every control's name and box, and how far the last one stands clear of the status line, CSS
 *  px (null: no line, or not itself at its centre), there and where the keyboard's focus brings it from the page's top. */
const HOME_END = `(async () => {
  const main = document.querySelector("main");
  const controls = [...main.querySelectorAll("button, a[href], input, select, summary")].filter(
    (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility === "visible",
  );
  const box = (e) => e.getBoundingClientRect();
  const last = controls.at(-1);
  const bar = document.querySelector("footer[data-status-bar]");
  const clear = () => {
    const r = box(last);
    const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (bar.hasAttribute("data-status-bar-away") || !last.contains(at)) return null;
    return Math.round((box(bar).top - r.bottom) * 10) / 10;
  };
  main.scrollTop = 0;
  last.focus();
  await new Promise((ok) => setTimeout(ok, 300));
  const focused = clear();
  last.blur();
  main.scrollTop = main.scrollHeight;
  await new Promise((ok) => setTimeout(ok, 100));
  return {
    bar: Math.round(box(bar).height * 10) / 10,
    focused,
    end: clear(),
    boxes: controls.map((e) => [
      (e.getAttribute("aria-label") || e.textContent).trim().slice(0, 40),
      ...[box(e).left, box(e).top, box(e).width, box(e).height].map((v) => Math.round(v * 2) / 2),
    ]),
  };
})()`;

/** The toast of a phone that runs and isn't being saved: its words, clear of the keys and the screen; null for none. */
const TOAST = `(() => {
  const e = [...document.querySelectorAll("[data-sonner-toast]")].find((x) => x.textContent.includes("isn't being saved"));
  if (!e) return null;
  const r = e.getBoundingClientRect();
  const over = [...document.querySelectorAll("[data-phone-keys] [data-key], [data-phone-keys] [data-lcd]")].filter((k) => {
    const b = k.getBoundingClientRect();
    return b.left < r.right && b.right > r.left && b.top < r.bottom && b.bottom > r.top;
  });
  return { words: e.textContent.trim(), over: over.length, within: r.left >= 0 && r.right <= innerWidth, top: r.top };
})()`;

/** The toast once it stands still: it slides into its place, over the phone's lower keys on its way. */
async function toast(p) {
  const first = await p.eval(TOAST);
  if (!first) return null;
  await sleep(200);
  const now = await p.eval(TOAST);
  return now?.top === first.top ? now : null;
}

/** How long the line took to come after \`since\`, seconds, and the line. */
async function line(p, since) {
  const said = await until(() => p.eval(LINE).catch(() => null), 60000, "the line of the silent storage");
  return { ...said, after: Math.round((Date.now() - since) / 100) / 10 };
}

/** Whether a line came after its fifteen seconds and not long after them (the first second may be a part of one). */
const inTime = (s) => s >= 15 && s <= 25;

export async function storageSilent(h) {
  const { b, p, errors } = await h.page({ at: h.idb });
  /** At each of `WINDOWS`: what `read` (a page expression) gives, and a picture of what the page shows. */
  const at = async (name, read = "null") => {
    const got = {};
    for (const [label, [width, height, deviceScaleFactor]] of Object.entries(WINDOWS)) {
      const size = { width, height, deviceScaleFactor, mobile: label !== "desktop" };
      await p.send("Emulation.setDeviceMetricsOverride", size);
      await sleep(1000);
      got[label] = await p.eval(read);
      if (!h.shots) continue;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(h.shots, `storage-silent-${name}-${label}.png`), Buffer.from(data, "base64"));
    }
    await p.send("Emulation.clearDeviceMetricsOverride");
    await sleep(500);
    return got;
  };
  const shoot = async (name) => {
    if (h.shots) await at(name);
  };
  try {
    const made = await h.importDie(p);
    const its = (await state(p)).phones.find((x) => x.key === made.key);
    const name = its.name;

    // Home's own list, read again as when its tab is shown again: said at the page's foot, its controls where they were
    const both = `(async () => ({ home: await ${HOME_END}, line: ${LINE} }))()`;
    const before = await at("home-before", both);
    await p.eval(HOLD);
    await until(() => p.eval("window.__held === true || null"), 10000, "the database held on Home");
    let since = Date.now();
    await p.eval('window.dispatchEvent(new Event("focus")); true');
    const home = await line(p, since);
    const during = await at("home", both);
    await p.eval("window.__free()");
    await until(async () => ((await p.eval(LINE)) === null ? true : null), 30000, "Home's words gone");
    const after = await at("home-after", both);
    const room = Object.fromEntries(
      Object.entries(during).map(
        ([
          w,
          {
            home: { bar, end, focused },
          },
        ]) => [w, { bar, end, focused }],
      ),
    );
    const moved = Object.keys(WINDOWS).filter(
      (w) => new Set([before, during, after].map((s) => JSON.stringify(s[w].home.boxes))).size > 1,
    );

    // the phone's Start waits for its files, or for the core's other module, which waits as they do
    const apart = its.lle !== ((await state(p)).dsp === "lle");
    await showPhone(p, name);
    await p.eval(HOLD);
    await until(() => p.eval("window.__held === true || null"), 10000, "the database held");
    since = Date.now();
    await pressTaken(p, "button", `Start ${name}`, {
      what: `${name}'s Start`,
      taken: apart
        ? `[...document.querySelectorAll("main button")].some((e) => e.textContent.includes("Starting")) || null`
        : startTaken,
    });
    const phone = await line(p, since);
    const opening = (await state(p)).phone.state ?? "closed";
    await shoot("phone");
    await p.eval("window.__free()");
    const run = await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.steps >= 1 ? s : null),
      "the phone started once its files came",
    );
    const phoneAfter = await p.eval(LINE);

    // running, it is said that nothing of it is saved, and no more once it is
    await p.eval(HOLD);
    await until(() => p.eval("window.__held === true || null"), 30000, "the database held as the phone runs");
    const running = await until(() => toast(p), 180000, "the words for a phone that isn't saved");
    await shoot("running");
    await p.eval("window.__free()");
    await until(async () => ((await p.eval(TOAST)) === null ? true : null), 30000, "those words gone");
    const still = (await state(p)).phone.state;

    // the page's own start waits for what is kept: held before the page's first script
    const { identifier } = await p.send("Page.addScriptToEvaluateOnNewDocument", { source: HOLD });
    since = Date.now();
    await p.send("Page.reload");
    const start = await line(p, since);
    const counted = await p.eval("window.__lines");
    await shoot("start");
    await p.eval("window.__free()");
    const ready = () =>
      until(
        async () => {
          const s = await state(p).catch(() => null);
          return s && s.phase === "ready" && !s.model.scanning ? s : null;
        },
        120000,
        "Home once the database answers",
      );
    await ready();
    const startAfter = await p.eval(LINE);

    // the phones kept in files: the same database, held from before the page's start until the end
    await p.send("Page.navigate", { url: h.files });
    await until(() => p.eval("window.__held === true || null").catch(() => null), 60000, "the database held again");
    const found = await ready();
    const filed = await h.importDie(p);
    await powerOn(p, 1, (await state(p)).phones.find((x) => x.key === filed.key)?.name);
    await sleep(20000);
    const files = {
      storage: found.storage,
      answers: await p.eval(ANSWERS),
      lines: await p.eval("window.__lines"),
      state: (await state(p)).phone.state,
    };
    await p.send("Page.removeScriptToEvaluateOnNewDocument", { identifier });

    const checks = {
      said_on_home: Object.values(during).every((w) => w.line?.words === WORDS && !w.line.phone && w.line.within),
      nothing_moves_or_is_covered:
        moved.length === 0 && Object.values(room).every((w) => (w.end ?? -1) >= 0 && (w.focused ?? -1) >= 0),
      said_as_the_phone_starts:
        phone.words === WORDS && phone.phone === !apart && phone.within && opening === (apart ? "closed" : "opening"),
      said_at_the_start: start.words === WORDS && !start.phone && start.within && !start.starting,
      said_of_a_running_phone: running.words.includes(UNSAVED) && running.over === 0 && still === "running",
      after_its_seconds: inTime(home.after) && inTime(phone.after) && inTime(start.after),
      gone_with_the_answer: phoneAfter === null && startAfter === null && run.phone.state === "running",
      silent_database_no_matter_in_files:
        /^OPFS/.test(files.storage ?? "") &&
        !files.answers &&
        counted > 0 &&
        files.lines === 0 &&
        files.state === "running",
      no_errors: errors.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      apart,
      moved,
      room,
      home,
      phone,
      running,
      start,
      files,
      errors,
    };
  } finally {
    await b.close();
  }
}
