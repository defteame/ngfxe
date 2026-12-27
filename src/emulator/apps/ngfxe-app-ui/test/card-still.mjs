// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `card-still` scene, on the demo core at a phone's width (390 px): the emulated phone stands at one place and
// in one size in every state of the card beside it (nothing yet; a file on its way to the phone, waiting for the
// person's keys, ended; files from the phone coming, here, saved, broken off; both ways at once), since the person
// presses its keys meanwhile. Each state is a page of its own, held still (`?core=demo&still=1&queue=…&came=…`).
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, forgetPhone, powerOn, stageFacts } from "./drive.mjs";

/** Each state: its page's query, what shows that the card stands there, and what is pressed first. */
const STATES = [
  ["empty", { queue: "1", came: "empty" }, "[data-how-it-comes]"],
  ["sending", { queue: "sending", came: "empty" }, "[data-says]"],
  ["install", { queue: "install", came: "empty" }, "[data-phone-step]"],
  ["installed", { queue: "installed", came: "empty" }, "[data-says]"],
  ["queue-several", { queue: "several", came: "empty" }, "[data-says]"],
  ["queue-many", { queue: "many", came: "empty" }, "[data-group]"],
  ["queue-open", { queue: "many", came: "empty" }, "[data-group]", "[data-open-row]", '[aria-expanded="true"]'],
  ["coming", { came: "coming" }, "[data-came]"],
  ["picture", { came: "picture" }, "[data-came]"],
  ["card", { came: "card" }, "[data-came]"],
  ["saved", { came: "picture" }, "[data-came]", "[data-save-came]", "[data-came][data-saved]"],
  ["broken", { came: "broken" }, "[data-came]"],
  ["several", { came: "several" }, "[data-came]"],
  ["both", { queue: "sending", came: "picture" }, "[data-came]"],
  ["both-turn", { queue: "inbox", came: "picture" }, "[data-phone-step]"],
];

const VIEWPORT = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };

/** The phone's box and scale once two looks a while apart are the same. */
async function still(p) {
  let last = null;
  return until(
    async () => {
      const f = await stageFacts(p);
      const now = JSON.stringify([f.phone, f.scale]);
      const same = now === last;
      last = now;
      if (!same) await sleep(300);
      return same ? { phone: f.phone, scale: f.scale } : null;
    },
    10000,
    "the phone at rest",
  );
}

/** The card opened by the command's words in the palette, as a person opens it. */
async function openCard(p) {
  const key = { code: "KeyK", key: "k", windowsVirtualKeyCode: 75, modifiers: 2 };
  await p.key(key, true);
  await p.key(key, false);
  await until(() => p.eval(`!!document.querySelector("[cmdk-root]") || null`), 5000, "the palette");
  await p.send("Input.insertText", { text: "Send and receive files" });
  await sleep(300);
  await click(p, "[cmdk-item]", "Send and receive files");
}

export async function cardStill({ page, url }) {
  const at = (query) => {
    const u = new URL(url);
    u.search = new URLSearchParams({ core: "demo", still: "1", ...query }).toString();
    return u.href;
  };
  const { b, p, errors } = await page({ at: at(STATES[0][1]), viewport: VIEWPORT });
  const there = (sel) => until(() => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`), 10000, sel);
  try {
    const seen = {};
    for (const [i, [name, query, shown, press, then]] of STATES.entries()) {
      if (i > 0) {
        await p.send("Page.navigate", { url: at(query) });
        await until(
          () =>
            p
              .eval(`location.search === ${JSON.stringify(new URL(at(query)).search)} && !!window.__ngfxe`)
              .catch(() => null),
          15000,
          `the page of ${name}`,
        );
        forgetPhone();
      }
      await powerOn(p);
      // the card with nothing in it is opened by hand
      if (!(await p.eval(`!!document.querySelector("[data-install-panel]")`)) && name === "empty") await openCard(p);
      await there(`[data-install-panel] ${shown}`);
      if (press !== undefined) {
        await click(p, `[data-install-panel] ${press}`, "");
        await there(`[data-install-panel] ${then}`);
      }
      const card = await p.eval(
        `Math.round(document.querySelector("[data-install-panel]").getBoundingClientRect().height)`,
      );
      seen[name] = { ...(await still(p)), card };
    }
    const kinds = new Set(Object.values(seen).map((s) => JSON.stringify(s)));
    return { ok: kinds.size === 1 && errors.length === 0, states: STATES.length, seen, errors };
  } finally {
    await b.close();
  }
}
