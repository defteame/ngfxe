// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `usb-cable` scene: the USB cable of a phone that takes one (a 7610; `--die`, on a page that offers the models
// still being brought up) as a person uses it, in a desktop's window and an iPhone's (`--devices desktop,iphone`).
//
// A new phone instance, its first start's questions answered. The cable is put into the Pop-Port by the Configuration's
// row, taken out and put in again by its PC key, and shown by the row under Actions. Then `--card-files
// PICTURE,TEXT,JAVA,SYMBIAN` are added while the phone runs: the install queue sends each over the cable, the phone's own
// installer comes up for the two apps, and its questions are answered with the left selection key. A folder is made in the
// phone's memory, the text and the Java app added into it, both only saved there, and the folder deleted with them. The
// person's cable stays in through all of it. Taken out, it goes in by itself for a delete and comes out again; with a
// headset in, the headset makes room and is back afterwards. The phone must be on all along. A shot after each step
// (`--shots DIR`: PNGs by the device, and `usb-cable.json` with what the page said).

import { writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  choose,
  clickSettled,
  key,
  menuAway,
  menuSection,
  powerOn,
  reveal,
  screen,
  state,
  tapPhone,
  untilMachine,
} from "./drive.mjs";

const DEVICES = {
  desktop: { extra: ["--window-size=1440,900"] },
  iphone: { viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } },
};
/** The first start's questions: each key and how long the phone works on it, ms of its own time. */
const FIRST = [
  ["lsk", 4000],
  ["lsk", 22_000],
  ["rsk", 1500],
  ["end", 3000],
];
/** How long after them the phone has stored its clock and the operator's settings have come as a message, ms of its own
 *  time. */
const SETTLED_MS = 95_000;
/** The longest a file takes from its adding to its end, with the phone's questions, ms of its own time. */
const INSTALL_MS = 240_000;
/** The longest one change of the phone's files takes, ms of its own time. */
const CHANGE_MS = 60_000;
/** The longest a wait takes on the wall, ms (the phone's own DSP code in a browser). */
const WALL_MS = 20 * 60_000;
const CABLE = "usb-cable";
const HEADSET = "headset";
const U = { code: "KeyU", key: "u", windowsVirtualKeyCode: 85 };
/** The phone's memory as *All files* names it, and the folder in it that is the person's. */
const OWN = "Phone memory (C:)";
const NOKIA = "Nokia";
const MADE = "Weekend";

/** The install queue's rows, a page expression. */
const QUEUE = `[...document.querySelectorAll("[data-install-panel] li[data-item]")].map((l) => ({
  id: l.dataset.item,
  stage: l.dataset.stage,
  words: l.innerText.replace(/\\s+/g, " ").trim(),
}))`;

/** The scene, once per device. */
export async function usbCableScene({ page, importDie, at }, { shots, files, devices }) {
  if (files?.length !== 4) throw new Error("usb-cable: --card-files PICTURE,TEXT,JAVA,SYMBIAN");
  const runs = [];
  for (const device of devices) {
    const { b, p, errors } = await page({ at, dsp: null, ...DEVICES[device] });
    try {
      const run = await walk(p, {
        device,
        files,
        shots,
        start: async () => {
          await importDie(p);
          await powerOn(p, 1);
        },
      });
      runs.push({ ...run, ok: run.ok && errors.length === 0, errors });
    } finally {
      await b.close();
    }
  }
  if (shots) writeFileSync(join(shots, "usb-cable.json"), JSON.stringify(runs, null, 2));
  return { ok: runs.every((r) => r.ok), runs };
}

async function walk(p, { device, files, shots, start }) {
  const steps = [];
  let n = 0;
  const shot = async (name) => {
    if (!shots) return;
    const taken = () => p.send("Page.captureScreenshot", { format: "png" });
    // a busy computer may draw nothing for longer than a command waits: asked once more, the picture is not what is tried
    const { data } = await taken().catch(taken);
    writeFileSync(join(shots, `${device}-${String(++n).padStart(2, "0")}-${name}.png`), Buffer.from(data, "base64"));
  };
  const step = async (name, f) => {
    // a step stands on the one before
    if (steps.some((s) => !s.ok)) return;
    const t = Date.now();
    try {
      const seen = await f();
      if (!(await state(p)).phone.powered) throw new Error("the phone is off");
      steps.push({ name, ok: true, s: Math.round((Date.now() - t) / 1000), ...seen });
    } catch (e) {
      await shot(`${name}-failed`).catch(() => null);
      const queue = await p.eval(QUEUE).catch(() => null);
      const { log, phone } = (await state(p).catch(() => null)) ?? {};
      steps.push({
        name,
        ok: false,
        why: String(e?.message ?? e).slice(0, 4000),
        queue,
        attached: phone?.attached,
        log: log?.slice(-20),
      });
    }
  };
  const has = (selector) => p.eval(`!!document.querySelector(${JSON.stringify(selector)}) || null`);
  const words = (selector) =>
    p.eval(`document.querySelector(${JSON.stringify(selector)})?.textContent.replace(/\\s+/g, " ").trim() ?? null`);
  const names = (list, of) =>
    p.eval(`[...document.querySelectorAll(${JSON.stringify(list)})].map((l) => l.getAttribute(${JSON.stringify(of)}))`);
  const rows = () => names("li[data-file]", "aria-label");
  const folders = () => names("li[data-folder]", "data-folder");
  const ran = async (ms) => {
    const from = (await state(p)).phone.guest_ms;
    await untilMachine(p, (s) => (s?.phone.guest_ms >= from + ms ? s : null), `${ms} ms of the phone's time`, {
      wall: WALL_MS,
    });
  };
  /** The PC's keys back to the phone, as a click on it gives them: from a panel's button they'd work the button. */
  const toPhone = () => p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
  const press = async (name) => {
    await menuAway(p);
    await toPhone();
    await tapPhone(p, name, 200, 600);
  };
  /** What is in the Pop-Port once it is `what` (null: nothing). */
  const attached = (what, ms = 15_000) =>
    untilMachine(
      p,
      (s) => {
        const [port] = (s?.phone.attached ?? []).filter((a) => a === CABLE || a === HEADSET);
        return (port ?? null) === what ? { port: what } : null;
      },
      `${what ?? "nothing"} in the Pop-Port`,
      { guest: ms, wall: WALL_MS },
    );
  /** The Configuration's Pop-Port set to `value` ("": none), a shot of the row, the keyboard back to the phone. */
  const plug = async (value, name) => {
    await menuSection(p, "config");
    await reveal(p, '[data-config-row="pop_port"] select[name="pop_port"]');
    await choose(p, "pop_port", value);
    await attached(value === "" ? null : value);
    await sleep(400);
    await shot(name);
    await menuAway(p);
    await toPhone();
  };
  const read = () => until(() => has('[data-files-read="ready"]'), 180_000, "the phone's files read");
  const toKinds = async () => {
    await menuSection(p, "files");
    while (await has("[data-files-back]")) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(400);
    }
    await until(() => has('[data-files="kinds"]'), 10_000, "the kinds");
    await read();
  };
  const into = async (...path) => {
    for (const name of path) {
      const row = `li[data-folder=${JSON.stringify(name)}] [data-row]`;
      await until(() => has(row), 60_000, `the folder ${name}`);
      await p.eval(`document.querySelector(${JSON.stringify(row)}).scrollIntoView({ block: "center" })`);
      await clickSettled(p, row, "");
      await sleep(300);
    }
  };
  const toNokia = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    await into(OWN, NOKIA);
  };
  /** `f` true within the time one change of the phone's files takes; what the page said meanwhile, and whether the cable
   *  was in. */
  const changed = async (what, f) => {
    const said = [];
    let cable = false;
    await untilMachine(
      p,
      async (s) => {
        cable ||= s.phone.attached.includes(CABLE);
        const now = (await words("[data-files-saving]")) ?? (await words("[data-card-doing]"));
        if (now !== null && said.at(-1) !== now) said.push(now);
        return now === null && (await f()) ? true : null;
      },
      what,
      { guest: CHANGE_MS, wall: WALL_MS },
    );
    return { said, cable };
  };
  /** The queue run to its end from the files just added: every question of the phone answered with its left selection key
   *  once its screen stands still. Each file's stages, and how often the phone asked. */
  const installed = async (count, name) => {
    await until(() => has("[data-install-panel]"), 15_000, "the install queue");
    const stages = {};
    let [asked, last, shown] = [0, null, null];
    const from = (await state(p)).phone.guest_ms;
    for (;;) {
      const queue = await p.eval(QUEUE);
      for (const q of queue) {
        const seen = (stages[q.id] ??= []);
        if (seen.at(-1)?.stage !== q.stage) seen.push({ stage: q.stage, words: q.words });
      }
      const now = queue.map((q) => q.stage).join(",");
      if (now !== shown) {
        shown = now;
        await sleep(300);
        await shot(`${name}-${queue.find((q) => q.stage !== "installed" && q.stage !== "checked")?.stage ?? "end"}`);
      }
      if (queue.length === count && queue.every((q) => q.stage === "installed")) break;
      const bad = queue.find((q) => ["refused", "cancelled", "name_taken"].includes(q.stage));
      if (bad) throw new Error(bad.words);
      if ((await state(p)).phone.guest_ms > from + count * INSTALL_MS)
        throw new Error(`not installed after ${asked} answers: ${JSON.stringify(queue)}`);
      const face = await screen(p);
      const asks = queue.some((q) => q.stage === "waiting_phone" || q.stage === "sent");
      if (asks && face === last) {
        await shot(`${name}-asked`);
        await press("lsk");
        asked += 1;
        last = null;
      } else last = asks ? face : null;
      await ran(1500);
    }
    return { stages, asked };
  };
  const [picture, text] = files.map((f) => basename(f));

  await step("new-phone", async () => {
    await start();
    await ran(30_000);
    for (const [k, ms] of FIRST) {
      await press(k);
      await ran(ms);
    }
    await ran(SETTLED_MS);
    // the message's note (Show, Exit) lies over whatever comes next: closed, and the light on
    for (const k of ["end", "rsk", "end"]) {
      await press(k);
      await ran(1500);
    }
    await shot("idle");
  });
  await step("cable-in", async () => {
    await plug(CABLE, "configuration");
    await ran(3000);
    await press("end");
    await shot("cable");
  });
  await step("by-its-key", async () => {
    await toPhone();
    for (const what of [null, CABLE]) {
      await key(p, U, true);
      await sleep(80);
      await key(p, U, false);
      await attached(what);
      await ran(2000);
    }
    await menuSection(p, "actions");
    await p.eval(`document.querySelector('select[name="actions_pop_port"]').scrollIntoView({ block: "center" })`);
    await sleep(400);
    await shot("actions");
    const value = await p.eval(`document.querySelector('select[name="actions_pop_port"]').value`);
    if (value !== CABLE) throw new Error(`Actions shows ${value}`);
  });
  await step("added", async () => {
    await toKinds();
    await shot("kinds");
    if (!(await has("[data-files-head] [data-add-files]"))) throw new Error("no Add files… at the kinds");
    await p.setFiles("ngfxe_add", files);
    const went = await installed(files.length, "added");
    await attached(CABLE);
    await press("menu");
    await ran(8000);
    await shot("menu-on-the-phone");
    await press("end");
    await toKinds();
    await clickSettled(p, '[data-files-kind="photos"]', "");
    await read();
    await sleep(500);
    await shot("photos");
    const photos = await rows();
    if (!photos.includes(picture)) throw new Error(`the photos: ${photos.join(", ")}`);
    await toKinds();
    await clickSettled(p, '[data-files-kind="apps"]', "");
    await read();
    await sleep(500);
    await shot("apps");
    return { ...went, photos, apps: await rows() };
  });
  await step("folder", async () => {
    await toNokia();
    await shot("nokia");
    await clickSettled(p, "[data-new-folder]", "");
    await until(() => has("[data-new-folder-go]"), 10_000, "the folder's name asked");
    await p.eval(`document.querySelector("[data-new-folder-name]").focus()`);
    await p.send("Input.insertText", { text: MADE });
    await sleep(400);
    await shot("folder-ask");
    await clickSettled(p, "[data-new-folder-go]", "");
    const made = await changed("the folder made", async () => (await folders()).includes(MADE));
    await shot("folder-made");
    await into(MADE);
    const two = [files[1], files[2]];
    await p.setFiles("ngfxe_add", two);
    // the queue comes up, and on a phone's window the menu goes away for it
    await until(
      async () =>
        !(await has('[data-menu="sheet"]')) && (await p.eval(QUEUE)).length === files.length + two.length ? true : null,
      15_000,
      "the files in the queue",
    );
    await toNokia();
    await into(MADE);
    const filled = await changed("the files in the folder", async () => {
      const there = await rows();
      return there.includes(text) && there.length === two.length;
    });
    await sleep(500);
    await shot("folder-filled");
    // a program put into a folder is a file there like the text: nothing installs it, and the queue doesn't say so
    await menuAway(p);
    const kept = await until(
      async () => {
        const done = (await p.eval(QUEUE)).slice(files.length).filter((q) => q.stage === "installed");
        return done.length === two.length ? done.map((q) => q.words) : null;
      },
      60_000,
      "both files done in the queue",
    );
    await shot("folder-saved");
    if (kept.some((w) => !w.includes("Saved") || /install/i.test(w)))
      throw new Error(`in the queue: ${kept.join("; ")}`);
    await toNokia();
    await clickSettled(p, `li[data-folder=${JSON.stringify(MADE)}] [data-delete-folder]`, "");
    await until(() => has("[data-delete-folder-ask]"), 10_000, "the delete's question");
    await sleep(400);
    await shot("folder-delete-ask");
    const asked = await words("[data-delete-folder-ask]");
    await clickSettled(p, "[data-delete-folder-ask] button", "Delete");
    const gone = await changed("the folder deleted", async () => !(await folders()).includes(MADE));
    await shot("folder-deleted");
    await attached(CABLE);
    return { made, filled, kept, asked, gone, left: await folders() };
  });
  /** `picture` deleted from the phone's pictures. */
  const deleted = async (name) => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="photos"]', "");
    await read();
    await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(picture)}] [data-delete-file]`, "");
    await until(() => has("[data-delete-ask]"), 10_000, "the delete's question");
    await sleep(400);
    await clickSettled(p, "[data-delete-ask] button", "Delete");
    const how = await changed("the picture deleted", async () => !(await rows()).includes(picture));
    await shot(name);
    return how;
  };
  await step("by-itself", async () => {
    await plug("", "taken-out");
    const how = await deleted("deleted");
    if (!how.cable) throw new Error("deleted with no cable seen in");
    // out again once nothing needs it
    await attached(null, CHANGE_MS);
    return how;
  });
  await step("for-the-headset", async () => {
    await plug(HEADSET, "headset");
    await toKinds();
    await p.setFiles("ngfxe_add", [files[0]]);
    await untilMachine(p, (s) => (s?.phone.attached.includes(CABLE) ? true : null), "the cable in for the file", {
      guest: CHANGE_MS,
      wall: WALL_MS,
    });
    await shot("headset-out");
    // the words stand in a desktop's status bar; a phone's window has no line for them, there they are read out alone
    const line = device === "desktop" ? "[data-hint-words]" : '[role="status"]';
    const said = await until(
      () =>
        p.eval(`[...document.querySelectorAll(${JSON.stringify(line)})]
          .map((l) => l.textContent.trim()).find((l) => l.startsWith("The headset is out")) ?? null`),
      10_000,
      "the words for the headset taken out",
    );
    await attached(HEADSET, INSTALL_MS);
    await shot("headset-back");
    return { said };
  });
  return { ok: steps.length === 7 && steps.every((s) => s.ok), device, steps };
}
