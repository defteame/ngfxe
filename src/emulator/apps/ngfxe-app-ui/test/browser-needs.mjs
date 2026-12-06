// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `browser-needs` scene: a browser without OffscreenCanvas (removed by a script before the page's own, as in
// Safari before 16.4), on the die. The app starts and the die becomes a phone; the card's Start names the missing
// feature and the versions that have it (`@ngfxe/core`'s needs) and starts nothing. The page keeps working: the card's
// menu and Configure sheet open and close, a model's page and Home again with the phone listed, no exception.
//
// The page and the die's import are the harness's (`h`: e2e.mjs's `page`, `importDie`); the driving is drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  configure,
  phoneRow,
  showPhone,
  state,
  toHome,
  toModel,
  pressTaken,
  startTaken,
} from "./drive.mjs";

/** The page's script before its own: no OffscreenCanvas, and no canvas that hands its control to a worker. */
const NO_OFFSCREEN = `delete window.OffscreenCanvas; delete HTMLCanvasElement.prototype.transferControlToOffscreen;`;

/** The scene, over the harness's `h`. */
export function browserNeedsScenes(h) {
  return { test_browser_needs: () => browserNeeds(h) };
}

/** Whether the page's root holds the app (a page left blank holds nothing). */
const WHOLE = `(document.getElementById("root")?.children.length ?? 0) > 0`;

async function browserNeeds({ page, importDie }) {
  const { b, p, errors } = await page({ preload: NO_OFFSCREEN });
  try {
    const taken = await p.eval(
      `typeof OffscreenCanvas === "undefined" && typeof HTMLCanvasElement.prototype.transferControlToOffscreen === "undefined"`,
    );
    const made = await importDie(p);
    // the card's Start, as a person presses it
    await showPhone(p, made.name);
    await pressTaken(p, "button", `Start ${made.name}`, {
      what: `${made.name}'s Start`,
      taken: (s) => s?.message?.error === true || startTaken(s),
    });
    const said = await until(
      async () => {
        const s = await state(p);
        return s?.message?.error === true && /OffscreenCanvas/.test(s.message.text) ? s.message.text : null;
      },
      15000,
      "the browser's lack said",
    ).catch(() => null);
    // a moment for anything that would start: nothing does
    await sleep(2000);
    const after = await state(p);
    const started = after.phone.open === true;
    const shown = await p.eval(`document.body.innerText.includes("OffscreenCanvas")`);
    const wholeAfterStart = await p.eval(WHOLE);
    // the page still works: the card's menu and its Configure sheet, opened and closed; a model's page and Home again
    let works = false;
    try {
      await configure(p, made.name);
      await clickSettled(p, '[role="dialog"] button', "Cancel");
      await until(
        async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)),
        10000,
        "the sheet closed",
      );
      await toModel(p, made.image.product);
      await toHome(p);
      works = await until(
        () => p.eval(`!!document.querySelector(${JSON.stringify(phoneRow(made.name))})`),
        10000,
        "the phone listed on Home again",
      ).catch(() => false);
    } catch (e) {
      errors.push(`the page after Start: ${e.message}`);
    }
    const whole = wholeAfterStart && (await p.eval(WHOLE));
    return {
      ok: taken && said !== null && !started && shown && whole && works && errors.length === 0,
      taken,
      said,
      started,
      shown,
      whole,
      works,
      errors,
    };
  } finally {
    await b.close();
  }
}
