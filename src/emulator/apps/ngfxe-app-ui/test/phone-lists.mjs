// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `phone-lists` scene: the lists of a real phone in *Phone content*. Each one the phone gives a computer has a row,
// opens and is read, right after the start; the others have none, and a line under the rows names them. *Export all
// content* has the same lists and writes them, with nothing to untick; at its end it says of a phone that gives its own
// contacts alone that the SIM card's stay on it.
// `shots`: a folder for what the page showed (emulator output: outside the repository).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, clickSettled, menuSection, powerOn, stop } from "./drive.mjs";

const LISTS = ["contacts", "messages", "calendar", "calls"];
/** The kinds' rows, and the line on what stays on the phone. */
const KINDS = `(() => {
  const at = document.querySelector('[data-files="kinds"]') ?? document.querySelector("[data-files]");
  const rows = [...document.querySelectorAll("[data-files-kind]")].map((x) => x.dataset.filesKind);
  return rows.length === 0 ? null : { rows, stays: at?.querySelector("[data-lists-stay]")?.textContent ?? null };
})()`;
/** How an opened list ended: `read`, or what the page says of one that gave nothing; null while it waits or is read. */
const ENDED = `document.querySelector("[data-personal]") === null || document.querySelector("[data-list-reading]") !== null ? null : document.querySelector("[data-list-ended]")?.textContent ?? (document.querySelector("[data-list-read]") ? "read" : null)`;
const DIALOG = `(() => {
  const at = document.querySelector('[data-export-dialog][aria-busy="false"]');
  if (at === null) return null;
  const ticks = [...at.querySelectorAll('[data-export-kind^="list "]')].map((x) => x.dataset.exportKind.slice(5));
  return { lists: ticks, stays: at.querySelector("[data-lists-stay]")?.textContent ?? null };
})()`;
const DONE = `(() => {
  const at = document.querySelector("[data-export-done]");
  const bad = document.querySelector("[data-export-unread]");
  return at?.textContent ?? bad?.textContent ?? null;
})()`;

export async function phoneListsScene(h) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  const shot = async (name) => {
    if (!h.shots) return;
    await sleep(500);
    mkdirSync(h.shots, { recursive: true });
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(h.shots, `${name}.png`), Buffer.from(data, "base64"));
  };
  const seen = { read: {} };
  try {
    await h.importDie(p);
    await powerOn(p, 1);
    await menuSection(p, "files");
    seen.kinds = await until(() => p.eval(KINDS), 60000, "the kinds");
    const has = seen.kinds.rows.filter((r) => LISTS.includes(r));
    for (const list of has) {
      await clickSettled(p, `[data-files-kind="${list}"]`, "");
      const t = Date.now();
      const how = await until(() => p.eval(ENDED), 240000, `${list} read`);
      seen.read[list] = { how, ms: Date.now() - t };
      await click(p, "[data-files-back]", "");
    }
    await shot("kinds");
    await click(p, "[data-files-head] [data-export-files]", "");
    seen.dialog = await until(() => p.eval(DIALOG), 120000, "the export's list");
    await shot("export");
    await clickSettled(p, "[data-export-run]", "");
    seen.exported = await until(() => p.eval(DONE), 600000, "the export's end");
    await shot("exported");
    await clickSettled(p, '[role="dialog"]:has([data-export-dialog]) button', "Close");
    // gone before Stop puts the menu's sheet away: Escape is the upper window's while that closes
    await until(
      () => p.eval(`document.querySelector("[data-export-dialog]") === null || null`),
      5000,
      "the export closed",
    );
    await stop(p);
    const left = LISTS.filter((l) => !has.includes(l));
    const named = (words) => (left.length === 0 ? words === null : left.every((l) => words?.includes(l) === true));
    // a phone that gives its own contacts alone says that the card's stay on it; one that gives them all misses nothing
    const card = "This phone doesn't share the contacts on its SIM card with a computer, so they aren't in the export.";
    const checks = {
      each_is_read: has.length > 0 && has.every((l) => seen.read[l].how === "read"),
      the_others_are_named: named(seen.kinds.stays) && named(seen.dialog.stays),
      the_export_has_the_same: JSON.stringify(seen.dialog.lists) === JSON.stringify(has),
      exported: seen.exported.startsWith("Exported "),
      the_card_is_said: left.length === 0 ? !seen.exported.includes("SIM card") : seen.exported.includes(card),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), lists: has, checks, seen, errors };
  } finally {
    dl.remove();
    await b.close();
  }
}
