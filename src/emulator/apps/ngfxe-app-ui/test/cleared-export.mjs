// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `cleared-export` scene: the whole way of a phone whose files the browser deletes while it runs, as Chrome does
// on a full disk or when a person clears the site's data (the DevTools' own deletion here). A phone comes in by *Import
// phone instance…* (`zip`: the trial made it, of the phone's flash image, with a memory card that has the file `file` in
// *Music files* where the phone takes one), a contact is written on its keys, the browser deletes the files, and a text
// comes in afterwards. *Export phone instance…* then gives a zip made from the phone itself, and says what isn't in it. The
// page is loaded anew, its Home has no phone; the zip is imported, and the phone started from it has the contact, the
// text and the card's file. The page and the downloads are the harness's (`h`: e2e.mjs's `page`, `downloads` and the
// page's address `at`); `shots`: a folder for what the page showed (emulator output: outside the repository).
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  answerExport,
  clickSettled,
  firstIdle,
  guestMs,
  guestWait,
  menuAway,
  menuSection,
  powerOn,
  screen,
  screenMoved,
  state,
  stop,
  tapPhone,
  typePhone,
  untilMachine,
} from "./drive.mjs";
import { TOASTS, toasts } from "./owner.mjs";
import { zipEntries } from "./zip-entries.mjs";

/** The phone's folder in the zip the trial made, and so its key. */
const KEY = "phone:gone-phone";
const NAME = "ann";
const NUMBER = "5551234";
const TEXT = "Bring the blue rope.";
/** How long the phone runs before its first key, ms of its own time. */
const RUNS_MS = 40_000;
/** How long after the last key a contact or a text is kept by the phone, ms of its own time. */
const KEEPS_MS = 15_000;
/** The longest a step waits on the wall, ms (the phone's own DSP code in a browser). */
const WALL_MS = 20 * 60_000;

/** On each phone's keys, by its product: a contact written from the idle screen. `[key, ms]`: a key, and how long after
 *  it the phone is left alone, ms of its own time; `{ text }`, `{ number }`: typed. `settled`: a Series 60 phone's, how
 *  long after its first start it has stored its clock (`firstIdle`). */
const WALKS = {
  // the 6220: Menu › Contacts (the third) › Add contact (its second), the name, the number
  "RH-20": {
    contact: ["lsk", "down", "down", "lsk", "down", "lsk", { text: NAME }, "lsk", { number: NUMBER }, "lsk"],
  },
  // the 6230: the same by its middle key
  "RH-12": {
    contact: [
      "select",
      "down",
      "down",
      "select",
      "down",
      "select",
      { text: NAME },
      "select",
      { number: NUMBER },
      "select",
    ],
  },
  // the 7610: Menu › Contacts (the second of its first row), New contact, the first name, the last
  // name, company and job title passed by, the number, Done. The first press down may only end the name's last letter;
  // where it does not, the fifth is past the first number's field in the next one's
  "RH-51": {
    settled: 143_000,
    contact: [["menu", 4000], "right", ["select", 3000], ["lsk", 1500], ["select", 3000], { text: NAME }].concat([
      "down",
      "down",
      "down",
      "down",
      "down",
      { number: NUMBER },
      ["rsk", 3000],
      "end",
    ]),
  },
};

export async function clearedExport(h, { zip, file, shots }) {
  const { b, p, errors } = await h.page({ preload: TOASTS });
  const dl = await h.downloads(b);
  const seen = {};
  let n = 0;
  const shot = async (name) => {
    if (!shots) return;
    await sleep(400);
    mkdirSync(shots, { recursive: true });
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `${String(++n).padStart(2, "0")}-${name}.png`), Buffer.from(data, "base64"));
  };
  const has = (selector) => p.eval(`!!document.querySelector(${JSON.stringify(selector)}) || null`);
  const ran = async (ms) => guestWait(p, await guestMs(p), ms);
  const walk = async (steps) => {
    for (const s of steps) {
      if (s.text) await typePhone(p, s.text);
      else if (s.number) for (const d of s.number) await tapPhone(p, d, 200, 400);
      else {
        const [key, ms] = Array.isArray(s) ? s : [s, 1200];
        const before = await screen(p);
        await tapPhone(p, key, 200, 0);
        await screenMoved(p, before);
        await ran(ms);
      }
    }
  };
  /** The phone of the zip `at`, imported: its row on Home. */
  const imported = async (at) => {
    await p.setFiles("ngfxe_instance", [at]);
    return until(
      async () => {
        const s = await state(p);
        return s && !s.model.scanning ? (s.phones.find((x) => x.key === KEY) ?? null) : null;
      },
      120_000,
      "the phone taken in",
    );
  };
  const toKinds = async () => {
    await menuSection(p, "files");
    while (await has("[data-files-back]")) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(400);
    }
    await until(() => has('[data-files-read="ready"]'), 180_000, "the phone's files read");
  };
  /** The words of the phone's list `kind`, read. */
  const list = async (kind) => {
    await toKinds();
    await clickSettled(p, `[data-files-kind="${kind}"]`, "");
    const read = `(() => {
      const at = document.querySelector("[data-personal]");
      if (at === null || document.querySelector("[data-list-reading]") !== null) return null;
      return document.querySelector("[data-list-read]") || document.querySelector("[data-list-ended]") ? at.innerText : null;
    })()`;
    return until(() => p.eval(read), 240_000, `the ${kind} read`);
  };
  /** The card's file, saved by *Phone content…*: whether it is the same bytes. */
  const cardFile = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    for (const folder of ["Memory card", "Music files"]) {
      const row = `li[data-folder^=${JSON.stringify(folder)}] [data-row]`;
      await until(() => has(row), 60_000, folder);
      await clickSettled(p, row, "");
      await sleep(300);
    }
    const name = basename(file);
    await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(name)}] [data-save-file]`, "");
    return readFileSync(await dl.wait(name)).equals(readFileSync(file));
  };
  const onTheNetwork = () =>
    untilMachine(
      p,
      () =>
        p.eval(
          `[...document.querySelectorAll("[data-menu-scroll] button")].some((b) => b.textContent.startsWith("Incoming message") && !b.disabled) || null`,
        ),
      "the phone on the network",
      { wall: WALL_MS },
    );
  try {
    const row = await imported(zip);
    const w = WALKS[row.product];
    if (!w) throw new Error(`${row.product}: no contact is written here (WALKS)`);
    await powerOn(p, 1, row.name);
    if (w.settled) {
      const press = (k) => tapPhone(p, k, 200, 0);
      seen.asked = await firstIdle(p, { press, ran, settled: w.settled });
    } else await ran(RUNS_MS);
    await shot("idle");
    await walk(w.contact);
    await ran(KEEPS_MS);
    await shot("contact");
    const before = await list("contacts");
    seen.contact_before = before.toLowerCase().includes(NAME) && before.includes(NUMBER);
    await menuAway(p);

    await p.send("Storage.clearDataForOrigin", { origin: new URL(h.at).origin, storageTypes: "all" });
    await ran(KEEPS_MS);
    // what comes in now is in the phone alone
    await menuSection(p, "actions");
    await onTheNetwork();
    await clickSettled(p, "[data-menu-scroll] button", "Incoming message");
    await clickSettled(p, 'textarea[name="text"]', "");
    await p.send("Input.insertText", { text: TEXT });
    await clickSettled(p, '[role="dialog"] button[type="submit"]', "Send");
    await ran(KEEPS_MS);
    await shot("deleted");

    await menuSection(p, "actions");
    await clickSettled(p, '[data-section-body="actions"] button', "Export phone instance");
    await answerExport(p);
    const t0 = Date.now();
    const out = await dl.wait(".zip", 200_000);
    seen.export_ms = Date.now() - t0;
    const entries = zipEntries(readFileSync(out));
    seen.export = entries.map((e) => `${e.name} ${e.data.length}`);
    await sleep(1000);
    seen.said = await toasts(p);
    await shot("exported");
    await stop(p);

    await p.send("Page.reload");
    const home = await until(
      async () => {
        const s = await state(p).catch(() => null);
        return s?.route === "home" && !s.model.scanning ? s : null;
      },
      60_000,
      "Home after the reload",
    );
    seen.home = home.phones.map((x) => x.name);
    await shot("reloaded");

    const back = await imported(out);
    seen.name = [row.name, back.name];
    await powerOn(p, 1, back.name);
    await ran(RUNS_MS);
    await shot("back");
    seen.contacts = await list("contacts");
    await shot("contacts");
    seen.messages = await list("messages");
    await shot("messages");
    seen.card = file ? await cardFile() : null;
    await shot("card");
    await stop(p);
    const checks = {
      the_contact_was_there: seen.contact_before,
      without_the_history: !entries.some((e) => /\/(snapshots|replays|screenshots|sounds)\//.test(e.name)),
      says_what_is_not_in_it: seen.said.some((t) => /without its snapshots, screenshots and captured sounds/.test(t)),
      gone_after_the_reload: seen.home.length === 0,
      its_name_is_back: back.name === row.name,
      the_contact_is_back: seen.contacts.toLowerCase().includes(NAME) && seen.contacts.includes(NUMBER),
      the_text_is_back: seen.messages.includes(TEXT),
      the_card_s_file_is_back: seen.card !== false,
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, seen, errors };
  } catch (e) {
    await shot("failed").catch(() => null);
    throw e;
  } finally {
    dl.remove();
    await b.close();
  }
}
