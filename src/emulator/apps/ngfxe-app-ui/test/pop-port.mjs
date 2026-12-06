// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `pop-port` scene: the Pop-Port's identified accessories plugged in and pulled out by the Configuration's
// row while the phone runs, and kept for its next start. The page, the die's phone, the screen waits and the operator's
// settings notes are the harness's (`h`: e2e.mjs's `page`, `importDie`, `stillScreen`, `sameScreen`, `changedScreen`,
// `answerSettings`, `steps` and `--shots`); the driving is drive.mjs's.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  choose,
  key,
  KEYS,
  menuAway,
  menuSection,
  powerOn,
  pressPhone,
  screen,
  settledCentre,
  state,
  stop,
  takesSettingsNote,
  untilMachine,
} from "./drive.mjs";

/** The Configuration's Pop-Port row in the light and dark themes (set by the command palette: the page keeps its own
 *  theme whatever the system says), each shot clipped to the row, after the scene's checks: `pop-port-row-light.png`
 *  and `pop-port-row-dark.png` in `dir`. */
async function rowShots(p, dir) {
  await p.send("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 1600,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const palette = async (words) => {
    await until(() => p.eval(`!document.querySelector('[cmdk-input]')`), 10000, "the palette closed");
    const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17 };
    const k = { code: "KeyK", key: "k", windowsVirtualKeyCode: 75 };
    await key(p, ctrl, true, 2);
    await key(p, k, true, 2);
    await key(p, k, false, 2);
    await key(p, ctrl, false);
    await until(() => p.eval(`!!document.querySelector('[cmdk-input]')`), 10000, "the command palette");
    await p.send("Input.insertText", { text: words });
    await until(() => p.eval(`document.querySelector('[cmdk-item]')?.textContent ?? null`), 10000, words);
    await key(p, KEYS.enter, true);
    await key(p, KEYS.enter, false);
    await until(() => p.eval(`!document.querySelector('[cmdk-input]')`), 10000, "the palette closed");
  };
  for (const scheme of ["light", "dark"]) {
    await palette(`Theme: ${scheme}`);
    await menuSection(p, "config");
    await sleep(600);
    await p.eval(`document.querySelector('[data-config-row="pop_port"]')?.scrollIntoView({ block: "start" })`);
    await sleep(400);
    const clip = await p.eval(`(() => {
      const r = document.querySelector('[data-config-row="pop_port"]').getBoundingClientRect();
      return { x: r.left - 12, y: r.top - 12, width: r.width + 24, height: r.height + 24, scale: 2 };
    })()`);
    const { data } = await p.send("Page.captureScreenshot", { format: "png", clip });
    writeFileSync(join(dir, `pop-port-row-${scheme}.png`), Buffer.from(data, "base64"));
  }
  await p.send("Emulation.clearDeviceMetricsOverride", {});
}

/** The Pop-Port's identified accessories as a person works them (--die: a phone whose Pop-Port takes them), on a phone
 *  made as the app makes it (nothing on the Pop-Port). First the operator's settings notes are answered where they
 *  cover the idle screen (the network sends them at first registration; every check is held to the idle screen under
 *  them), their machine times kept (`settings_note`). At the idle screen, the *Pop-Port* choice set to the car kit while
 *  the phone runs: the screen changes (the car icon), and the Phone menu's Car kit status (what ticks its item) and the
 *  phone's options keep it. Set to None: the row says the phone notices at its next key press; End pressed: the idle
 *  screen again (the phone notices a pulled accessory at its next exchange) and the row's words gone. The loopset:
 *  another icon. Then the phone is stopped and started from its memory: the loopset kept and back on the line, its icon
 *  on the idle screen. Screens are compared by shape, whatever the display's light (`sameScreen`, `changedScreen`).
 *  With `shots` (a folder), the row and the idle screen with the car kit are kept there. */
export async function popPort({
  page,
  importDie,
  stillScreen,
  sameScreen,
  changedScreen,
  answerSettings,
  steps,
  shots,
}) {
  if (shots) mkdirSync(shots, { recursive: true });
  const { b, p, errors } = await page();
  try {
    const made = await importDie(p);
    await powerOn(p, steps);
    // the operator's settings notes answered first, found by the idle screen as it first held still; every check is
    // held to the idle screen under them. A phone that takes no note goes straight to its idle screen.
    const note = takesSettingsNote(made.image.product);
    const settingsNote = note ? await answerSettings(p, { idle: await stillScreen(p, 3000, 120000), note }) : null;
    const idle = await stillScreen(p, 3000, 300000);
    const set = async (value) => {
      await menuSection(p, "config");
      await settledCentre(p, '[data-config-row="pop_port"] select[name="pop_port"]');
      await choose(p, "pop_port", value);
      // the keyboard back to the phone (`choose` focused the select)
      await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    };
    const kept = (value) =>
      untilMachine(p, (s) => (s?.phone.pop_port === value ? s : null), `the phone's options keeping "${value}"`, {
        guest: 15000,
      });
    // the car kit plugged in by the row
    await set("car-kit");
    await kept("car-kit");
    // the one Pop-Port row: no headset switch of its own
    const row = await p.eval(`(() => {
      const r = document.querySelector('[data-config-row="pop_port"]');
      const headset = document.querySelector('[data-config-row="headset"]') !== null;
      return r ? { caption: r.querySelector('[data-slot="caption"]')?.textContent ?? null, headset_row: headset } : null;
    })()`);
    const ticked = await p.eval(`document.querySelector('[data-config-row="pop_port"] select')?.value === "car-kit"`);
    await menuAway(p);
    const car = await untilMachine(
      p,
      async () => {
        const now = await screen(p);
        return changedScreen(now, idle) ? now : null;
      },
      "the car kit's icon on the idle screen",
      { guest: 15000 },
    );
    const carShown = await stillScreen(p);
    if (shots) writeFileSync(join(shots, "pop-port-idle-car-kit.png"), Buffer.from(carShown, "base64"));
    // what the Phone menu ticks its Car kit by: the status's accessory at the Pop-Port
    const menuTicked = ((await state(p))?.phone.attached ?? []).includes("car-kit");
    // pulled out by the row, noticed at the next key: the row says so until then
    await set("");
    await kept("");
    const pulled = `document.querySelector('[data-config-row="pop_port"] [data-pop-port-pulled]')?.textContent ?? null`;
    const noted = await p.eval(pulled);
    await menuAway(p);
    await pressPhone(p, "end");
    const out = await untilMachine(
      p,
      async () => (sameScreen(await screen(p), idle) ? true : null),
      "the idle screen without the car kit",
      { guest: 15000 },
    );
    await menuSection(p, "config");
    const noteGone = await until(
      async () => ((await p.eval(pulled)) === null ? true : null),
      10000,
      "the pulled note gone after the key",
    ).catch(() => false);
    // the loopset
    await set("loopset");
    await kept("loopset");
    await menuAway(p);
    const loop = await untilMachine(
      p,
      async () => {
        const now = await screen(p);
        return changedScreen(now, idle) && changedScreen(now, carShown) ? now : null;
      },
      "the loopset's icon on the idle screen",
      { guest: 15000 },
    );
    const loopShown = await stillScreen(p);
    // stopped and started again from its memory: the loopset put back
    await stop(p);
    await powerOn(p, steps);
    const again = await untilMachine(
      p,
      async (s) => (s?.phone.attached?.includes("loopset") && sameScreen(await screen(p), loopShown) ? true : null),
      "the loopset back on the line and its icon after the start",
      { guest: 30000 },
    );
    if (shots) await rowShots(p, shots);
    return {
      ok:
        row?.caption === null &&
        row?.headset_row === false &&
        ticked &&
        !!car &&
        menuTicked &&
        noted === "The phone notices at its next key press." &&
        !!out &&
        noteGone === true &&
        !!loop &&
        !!again &&
        errors.length === 0,
      product: made.image.product,
      settings_note: settingsNote,
      row,
      menu_ticked: menuTicked,
      pulled_note: noted,
      errors,
    };
  } finally {
    await b.close();
  }
}
