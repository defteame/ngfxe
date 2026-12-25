// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `stopped-save` scene: a phone stopped the moment it says it has a file, and started again at once. It says so
// before its flash holds the file's end, so the core lets it finish first (`Phone::settle_begin`): the phone started again has
// the file whole, the same bytes, and no mark on it. The page presses Stop itself, as soon as its own state says that the
// file is there: a driver outside it could come after the last write. The page, the die's phone and the downloads are the
// harness's (`h`).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { until } from "../../../../../tools/browser/cdp.mjs";
import { centre, click, clickSettled, menuSection, powerOn, state } from "./drive.mjs";

const NAME = "ngfxe-stop.bmp";

/** A picture of 128 by 128 pixels, no two rows alike: a Windows bitmap of 24 bits. */
function picture() {
  const side = 128;
  const b = Buffer.alloc(54 + side * side * 3);
  b.write("BM", 0, "latin1");
  b.writeUInt32LE(b.length, 2);
  b.writeUInt32LE(54, 10);
  b.writeUInt32LE(40, 14);
  b.writeInt32LE(side, 18);
  b.writeInt32LE(side, 22);
  b.writeUInt16LE(1, 26);
  b.writeUInt16LE(24, 28);
  b.writeUInt32LE(b.length - 54, 34);
  for (let i = 54, x = 1; i < b.length; i++) {
    x = (x * 1103515245 + 12345) & 0x7fffffff;
    b[i] = x >> 16;
  }
  return b;
}

/** Waits in the page for its first file to be on the phone, presses Stop and answers its question at once: how long that
 *  took, and how long until the page had closed the phone, ms. Its end is `window.__stopped`. */
const STOP_THEN = `(() => {
  const wait = async (f) => {
    for (;;) {
      const v = f();
      if (v) return v;
      await new Promise((ok) => setTimeout(ok, 10));
    }
  };
  window.__stopped = null;
  void (async () => {
    const item = await wait(() => {
      const i = window.__ngfxe.state().content.items[0];
      return i?.stage === "installed" || i?.stage === "refused" ? i : null;
    });
    if (item.stage === "refused") return (window.__stopped = { refused: item.words });
    const t = performance.now();
    document.querySelector("[data-top-bar] [data-way-home]").click();
    (await wait(() => document.querySelector('[data-stop-dialog] [data-stop-choice="now"]'))).click();
    await wait(() => window.__ngfxe.state().closing);
    const asked = Math.round(performance.now() - t);
    window.__asked = asked;
    await wait(() => !window.__ngfxe.state().closing);
    window.__stopped = { asked, closed: Math.round(performance.now() - t) };
  })();
})()`;

export async function stoppedSave(h) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  try {
    const made = await h.importDie(p);
    await h.withoutNetwork(p, made.name);
    await powerOn(p, h.steps);
    const sent = picture();
    const file = join(dl.dir, NAME);
    writeFileSync(file, sent);
    await p.eval(STOP_THEN);
    await h.dragAndDrop(p, await centre(p, "[data-phone-keys]"), [file]);
    await until(() => p.eval("window.__asked ?? window.__stopped"), 900000, "the picture on the phone, then Stop");
    // started again at once, while the core may still have it
    const again = await powerOn(p, 1, made.name);
    const stopped = await until(() => p.eval("window.__stopped"), 60000, "the stopped phone closed");
    await menuSection(p, "files");
    await until(
      () => p.eval(`document.querySelector("[data-files-read]")?.dataset.filesRead === "ready" || null`),
      180000,
      "the phone's files read",
    );
    await clickSettled(p, '[data-files-kind="pictures"]', "");
    const row = `li[data-file][aria-label="${NAME}"]`;
    const listed = await until(
      () => p.eval(`document.querySelector('${row}')?.textContent ?? null`),
      180000,
      "the picture in Pictures",
    );
    // a phone just started tidies its flash, so any of its files may count as being written until it has been quiet; a
    // file that is not whole is then marked as cut short
    const marksNow = () => p.eval(`[...document.querySelectorAll('${row} [data-mark]')].map((m) => m.dataset.mark)`);
    const marks = await until(
      async () => {
        const m = await marksNow();
        return m.includes("being-written") ? null : m;
      },
      300000,
      "the picture settled in the phone started again",
    );
    await click(p, `${row} [data-row]`, "");
    await until(() => p.eval(`document.querySelector("[data-save-shown]") !== null || null`), 30000, "its preview");
    await click(p, "[data-save-shown]", "");
    const kept = readFileSync(await dl.wait(NAME));
    const checks = {
      started_again: again.phone.state === "running",
      not_marked: marks.length === 0,
      same_bytes: kept.equals(sent),
      no_errors: errors.length === 0,
    };
    return {
      ok: Object.values(checks).every(Boolean),
      checks,
      stopped,
      listed,
      marks,
      bytes: { sent: sent.length, kept: kept.length },
      errors,
    };
  } catch (e) {
    const s = await state(p).catch(() => null);
    throw new Error(
      `${e.message}; ${JSON.stringify({ phone: s?.phone, items: s?.content.items, message: s?.message })}`,
      { cause: e },
    );
  } finally {
    dl.remove();
    await b.close();
  }
}
