// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `card-queue` scene, on the demo core: the card beside the phone with fifteen files in it, as a person uses it
// in a desktop's window, an upright phone's and a turned one's. Files added to others are shown at the list's end, lit
// for a moment, and the file at work stays in sight (not where a turned phone's window scrolls all of the card); an
// opened row is shown whole; with the keyboard alone a waiting file is taken off the list, the focus going to the next;
// *Cancel all* leaves the file at work; a file from the phone moves nothing under a person who is elsewhere in the
// list; and one that isn't saved goes only once its row has asked. With reduced motion (Chrome) nothing is lit.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { clickSettled, forgetPhone, powerOn } from "./drive.mjs";

const WINDOWS = {
  desktop: { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false },
  upright: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
  turned: { width: 844, height: 390, deviceScaleFactor: 3, mobile: true },
};
const TAB = { code: "Tab", key: "Tab", windowsVirtualKeyCode: 9 };
const BACK = { ...TAB, modifiers: 8 };
const ENTER = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13, text: "\r" };
const ESCAPE = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };

/** What the card shows, a page expression: the items by their groups, those lit, the rows whole in the list's room, and
 *  where the keyboard is. */
const CARD = `(() => {
  const card = document.querySelector("[data-install-panel]");
  const list = card?.querySelector("[data-install-list]");
  if (!list) return null;
  const at = list.getBoundingClientRect();
  const ids = (el) => [...(el?.querySelectorAll("[data-item]") ?? [])].map((l) => Number(l.dataset.item));
  const top = (r) => {
    const head = r.closest("section")?.querySelector("[data-queue-head]");
    const stays = head && getComputedStyle(head).position === "sticky";
    return stays ? Math.max(at.top, head.getBoundingClientRect().bottom) : at.top;
  };
  const whole = (r) => r.getBoundingClientRect().top >= top(r) - 1 && r.getBoundingClientRect().bottom <= at.bottom + 1;
  const rows = [...list.querySelectorAll("[data-queue-row]")];
  const now = card.querySelector("[data-queue-now]");
  const c = card.getBoundingClientRect();
  const n = now?.getBoundingClientRect();
  return {
    now: ids(now),
    nowInSight: !!n && n.top >= c.top && n.bottom <= (list.contains(now) ? c.bottom : at.top + 1),
    waiting: ids(card.querySelector('[data-group="Waiting"]')),
    lit: ids(card).filter((id) => card.querySelector('[data-item="' + id + '"]').hasAttribute("data-highlight")),
    whole: rows.filter(whole).map((r) => r.dataset.item ?? r.dataset.came),
    top: Math.round(list.scrollTop),
    sideways: list.scrollWidth - list.clientWidth,
    came: card.querySelectorAll("[data-came]").length,
    focus: document.activeElement?.getAttribute("aria-label") ?? null,
  };
})()`;

/** The keyboard's place in the list when it isn't whole in sight with its ring, a page expression: its name and the room
 *  over it and under it; null where it is whole. */
const CUT = `(() => {
  const list = document.querySelector("[data-install-list]");
  const el = document.activeElement;
  if (!list.contains(el)) return null;
  const at = list.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  const heading = el.closest("[data-queue-head]") ? null : el.closest("section")?.querySelector("[data-queue-head]");
  const stays = heading && getComputedStyle(heading).position === "sticky";
  const top = stays ? Math.max(at.top, heading.getBoundingClientRect().bottom) : at.top;
  const room = { over: Math.round(r.top - top), under: Math.round(at.bottom - r.bottom) };
  return Math.min(room.over, room.under) < 1 ? { name: el.getAttribute("aria-label") ?? el.innerText, ...room } : null;
})()`;

/** Which of the list's rows stands first in its room, and where. */
const FIRST = `(() => {
  const list = document.querySelector("[data-install-list]");
  const at = list.getBoundingClientRect();
  const mid = at.top + at.height / 2;
  const row = [...list.querySelectorAll("[data-item]")].find((r) => r.getBoundingClientRect().bottom > mid);
  return row ? { item: row.dataset.item, top: Math.round(row.getBoundingClientRect().top - at.top) } : null;
})()`;

/** How long the list has stood before its person moves it, ms. */
const STOOD_MS = 300;

/** The list moved to `top` by its person, once it stands: it glides to each file that comes, and a browser may take such
 *  a glide to its end over a scroll made meanwhile. */
const MOVED = (top) => `new Promise((done, fail) => {
  const list = document.querySelector("[data-install-list]");
  const now = () => list.scrollTop + " " + String(list.querySelectorAll("[data-came]").length);
  let [was, since] = [now(), performance.now()];
  const end = since + 10_000;
  const look = (t) => {
    if (now() !== was) [was, since] = [now(), t];
    if (t - since >= ${String(STOOD_MS)}) {
      list.dispatchEvent(new WheelEvent("wheel", { bubbles: true }));
      list.scrollTop = ${String(top)};
      done(true);
    } else if (t > end) fail(new Error("the list never stood: " + was));
    else requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
})`;

export async function cardQueue({ page, url, browser }) {
  const at = (query) => {
    const u = new URL(url);
    u.search = new URLSearchParams({ core: "demo", ...query }).toString();
    return u.href;
  };
  const seen = {};
  const faults = [];
  for (const [window, viewport] of Object.entries(WINDOWS)) {
    const { b, p, errors } = await page({ at: at({ queue: "more", came: "empty" }), viewport });
    const said = [];
    const need = (ok, what, facts) => {
      said.push({ what, ok, ...(ok ? {} : { facts }) });
      if (!ok) faults.push(`${window}: ${what}: ${JSON.stringify(facts)}`);
    };
    const card = (is, what, ms = 10000) =>
      until(
        async () => {
          const c = await p.eval(CARD);
          return c && is(c) ? c : null;
        },
        ms,
        what,
      ).catch(async () => {
        const c = await p.eval(CARD).catch(() => null);
        need(false, what, c);
        return c;
      });
    const press = async (key) => {
      await p.key(key, true);
      await p.key(key, false);
    };
    const go = async (query) => {
      const to = at(query);
      await p.send("Page.navigate", { url: to });
      await until(
        () => p.eval(`location.search === ${JSON.stringify(new URL(to).search)} && !!window.__ngfxe`).catch(() => null),
        15000,
        "the next page",
      );
      forgetPhone();
      await powerOn(p);
    };
    try {
      await powerOn(p);
      // two more files, a while after the fifteen
      const more = await card(
        (c) => c.waiting.length === 16 && c.whole.includes("17"),
        "the last file added in sight",
        15000,
      );
      need(more.lit.join() === "16,17", "both lit", more);
      need(
        more.waiting.join() === Array.from({ length: 16 }, (_, i) => i + 2).join(),
        "the order they were added in",
        more,
      );
      need(window === "turned" || (more.now.join() === "1" && more.nowInSight), "the file at work in sight", more);
      need(more.sideways <= 0, "nothing to scroll sideways", more);
      await card((c) => c.lit.length === 0, "the light gone", 6000);
      // a row opened: all of it in sight
      const row = '[data-item="9"]';
      await clickSettled(p, `${row} [data-open-row]`, "");
      await card((c) => c.whole.includes("9"), "an opened row whole");
      need(await p.eval(`document.querySelector('${row}').innerText.includes("Goes to Menu")`), "where it goes", null);
      // the keyboard alone: closed, taken off the list, and on to the next one
      await p.eval(`document.querySelector('${row} [data-open-row]').focus()`);
      await press(ESCAPE);
      need(
        await p.eval(`document.querySelector('${row} [data-open-row]').getAttribute("aria-expanded") === "false"`),
        "closed by Escape",
        null,
      );
      await press(TAB);
      const x = await p.eval(CARD);
      need(x.focus === "Cancel Tide Tables", "the keyboard on its ×", x);
      await press(ENTER);
      const gone = await card((c) => !c.waiting.includes(9), "a waiting file off the list");
      need(gone.waiting.length === 15, "the others still there", gone);
      await card((c) => c.focus === "Cancel Harbour.jpg", "the keyboard on the next row's ×");
      // on through the rows and back: always whole in sight
      const cut = [];
      for (const key of [...Array(9).fill(TAB), ...Array(14).fill(BACK)]) {
        await press(key);
        await sleep(30);
        const c = await p.eval(CUT);
        if (c !== null) cut.push(c);
      }
      need(cut.length === 0, "the keyboard's place whole in sight", cut);
      await clickSettled(p, "[data-cancel-all]", "");
      await until(
        () =>
          p.eval(
            `!document.querySelector('[data-group="Waiting"]') && !!document.querySelector('[data-queue-now] [data-item="1"]')`,
          ),
        5000,
        "the file at work alone",
      );

      // files from the phone, its person elsewhere in the list
      await go({ queue: "many", came: "several" });
      await until(() => p.eval(CARD), 10000, "the list");
      await p.eval(MOVED(620));
      await sleep(200);
      const before = { ...(await p.eval(FIRST)), came: (await p.eval(CARD)).came };
      const all = await card((c) => c.came === 5, "five files from the phone", 20000);
      await sleep(300);
      const after = { ...(await p.eval(FIRST)), came: all.came };
      need(before.came < 5, "some came after the list was moved", before);
      need(before.item === after.item && Math.abs(before.top - after.top) <= 1, "the list where it was", {
        before,
        after,
      });

      // one that isn't saved: asked first
      const file = '[data-came="received/1"]';
      await clickSettled(p, `${file} [data-clear-came]`, "");
      const asks = () =>
        p.eval(`document.querySelector('${file}')?.innerText.includes("Delete without saving?") ?? null`);
      await until(asks, 5000, "the question");
      await clickSettled(p, `${file} [data-keep-came]`, "");
      need((await asks()) === false, "kept", null);
      await clickSettled(p, `${file} [data-clear-came]`, "");
      await clickSettled(p, `${file} [data-delete-came]`, "");
      await until(async () => (await asks()) === null, 5000, "the file off the list");

      if (browser === "chrome" && window === "desktop") {
        await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
        await go({ queue: "more", came: "empty" });
        const still = await card(
          (c) => c.waiting.length === 16 && c.whole.includes("17"),
          "the same without motion",
          15000,
        );
        need(still.lit.length === 0, "nothing lit", still);
      }
    } catch (e) {
      faults.push(
        `${window}: ${String(e?.message ?? e).slice(0, 400)}: ${JSON.stringify(await p.eval(CARD).catch(() => null))}`,
      );
    } finally {
      await b.close();
    }
    if (errors.length > 0) faults.push(`${window}: ${errors.slice(0, 3).join("; ")}`);
    seen[window] = { checks: said.length, failed: said.filter((s) => !s.ok).map((s) => s.what) };
  }
  return { ok: faults.length === 0, seen, faults };
}
