// SPDX-License-Identifier: MPL-2.0
// *Phone content* of a phone that takes files on its memory card alone (a 7610, a 6600), as a person uses it: e2e.mjs's
// `card-content` scene in the web app (on a page that offers the models still being brought up; `--die`), in a
// desktop's window and an iPhone's (`--devices desktop,iphone`), and desktop-e2e.mjs's in the desktop app
// (`cardContentWalk`). A new phone instance with its empty card, its first start's questions answered; its kinds and
// *All files*; four files (`--card-files PICTURE,TONE,APP,TEXT`) added from the kinds (asked, the phone off, the card
// written, the phone on again) and said to be there with the way to them; each in its kind's folder of the card, the
// app and the text at its top; the phone's own File manager opened on the card by the way the page names, the picture
// opened there and the app installed into the phone's memory, so that the page lists it beside its file; its drives
// (*All files*): how long until they and the files of its ROM are there, a folder of the system on C: and one on Z:,
// and files saved from each, those of Z: found byte by byte in the flash image and the card's the file that was added;
// the two at the top deleted in one switching off, gone from the page and from the phone's File manager, the installed
// app still there; a folder made at the card's top, the four files added into it, and opened in the phone's File manager,
// then deleted with all in it, and gone from there too; the card taken out, and *Add files…* saying that there is none.
// The phone must be on and running after each change. A shot after each step (`--shots DIR`: PNGs by the device, and
// `card-content.json` with what the page said).

import { readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  menuAway,
  menuSection,
  powerOn,
  screen,
  screenMoved,
  state,
  tapPhone,
  untilMachine,
} from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const DEVICES = {
  desktop: { extra: ["--window-size=1440,900"] },
  iphone: { viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } },
};
/** How long the phone runs to its idle screen after a start, ms of its own time. */
const TO_IDLE_MS = 60_000;
/** How long after its first start's questions the phone has stored its clock, ms of its own time. */
const CLOCK_KEPT_MS = 75_000;
/** A 7610 and a 6600 by the bytes of their flash image, and the keys on the way through their File manager. `tools`: how
 *  far down the main menu the folder Tools is, the second of its row. `memory`: from the first of File manager's options to
 *  *Memory details*, and `free`: from the first line of those to the last, the free memory. `app`: on the card, from its
 *  first folder to the app put there, and `last`: to a folder after the phone's own four. A 7610's lists go round, a
 *  6600's end. */
const PHONES = {
  [40 << 20]: { tools: 6, memory: ["up", "up", "up"], free: ["up"], app: ["up", "up"], last: ["up"] },
  [32 << 20]: {
    tools: 5,
    memory: Array(7).fill("down"),
    free: Array(10).fill("down"),
    app: Array(4).fill("down"),
    last: Array(4).fill("down"),
  },
};
/** The keys from the idle screen to File manager's place in the menu (`Menu › Tools › File mngr.`), after the menu key. */
const toTheFiles = ({ tools }) => [...Array(tools).fill("down"), "right", "select", "down"];
/** The keys that open something, and how long the phone may take to draw it, ms of its own time: the menu's first time after
 *  a start takes the longest, and keys before it stands are lost. */
const OPENS = { menu: 15_000, select: 5000 };
/** The card's folders the picture and the tone go into, by the names the phone gives them. */
const HOMES = ["Images", "Sounds"];
/** The folder made on the card: the last there by its name. */
const MADE = "Weekend";
/** The installer's questions, each answered by the left soft key: install it, *Continue*, untrusted, and the memory. */
const INSTALLS = 4;
/** The drives, as *All files* names them. */
const [OWN, CARD, ROM] = ["Phone memory (C:)", "Memory card (E:)", "Built-in files (Z:)"];
/** The longest a step waits on the wall, ms (the phone's own DSP code in a browser). */
const WALL_MS = 20 * 60_000;

/** The scene in the web app, once per device. */
export async function cardContentScene({ page, importDie, downloads, at, die }, { shots, files, devices }) {
  const image = readFileSync(die);
  const runs = [];
  for (const device of devices) {
    const { b, p, errors } = await page({ at, dsp: null, ...DEVICES[device] });
    const dl = await downloads(b);
    try {
      const run = await cardContentWalk(p, {
        device,
        length: image.length,
        files,
        shots,
        image,
        saved: async (ending) => readFileSync(await dl.wait(ending)),
        start: async () => {
          await importDie(p);
          await powerOn(p, 1);
        },
        add: () => p.setFiles("ngfxe_add", files),
      });
      runs.push({ ...run, ok: run.ok && errors.length === 0, errors });
    } finally {
      dl.remove();
      await b.close();
    }
  }
  if (shots) writeFileSync(join(shots, "card-content.json"), JSON.stringify(runs, null, 2));
  return { ok: runs.every((r) => r.ok), runs };
}

/** The walk on one page: `start` makes the phone instance of a flash image of `length` bytes and starts it, `add` hands
 *  `files` (a picture, a tone, an app, a text) to *Add files…* with the kinds shown; `saved` waits for the bytes of the next
 *  file saved whose name ends so, and `image` is the flash image they are held to (without them nothing is saved). */
export async function cardContentWalk(p, { device, length, files, shots, start, add, image, saved }) {
  const phone = PHONES[length];
  if (!phone) throw new Error("card-content: no 7610's or 6600's flash image");
  if (files?.length !== 4) throw new Error("card-content: --card-files PICTURE,TONE,APP,TEXT");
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
      steps.push({ name, ok: true, s: Math.round((Date.now() - t) / 1000), ...seen });
    } catch (e) {
      await shot(`${name}-failed`).catch(() => null);
      steps.push({ name, ok: false, why: String(e?.message ?? e).slice(0, 4000) });
    }
  };
  const has = (selector) => p.eval(`!!document.querySelector(${JSON.stringify(selector)}) || null`);
  const words = (selector) =>
    p.eval(`document.querySelector(${JSON.stringify(selector)})?.textContent.replace(/\\s+/g, " ").trim() ?? null`);
  const ran = async (ms) => {
    const from = (await state(p)).phone.guest_ms;
    await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.guest_ms >= from + ms ? s : null),
      `${ms} ms of the phone's time`,
      { wall: WALL_MS },
    );
  };
  // each held the same time of the phone's own, however busy the host: a longer hold is a second press to its menus
  const press = async (name, stays = false) => {
    const before = await screen(p);
    await tapPhone(p, name, 200, 0);
    // (within the time its lights stay on after a key: their going off moves the screen too)
    let seen = await screenMoved(p, before, OPENS[name] ?? 6000);
    if (seen === null) {
      if (stays) return;
      throw new Error(`the screen stands after the key ${name}`);
    }
    await ran(OPENS[name] ?? 600);
    for (let k = 0; k < 10; k++) {
      const now = await screen(p);
      if (now === seen) return;
      seen = now;
      await ran(700);
    }
  };
  const read = () => until(() => has('[data-files-read="ready"]'), 180000, "the phone's files read");
  const toKinds = async () => {
    await menuSection(p, "files");
    while (await has("[data-files-back]")) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(400);
    }
    await until(() => has('[data-files="kinds"]'), 10000, "the kinds");
    await read();
  };
  const toCard = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    await into(CARD);
    await sleep(500);
  };
  const into = async (...folders) => {
    for (const name of folders) {
      const row = `li[data-folder=${JSON.stringify(name)}] [data-row]`;
      await until(() => has(row), 30000, `the folder ${name}`);
      await p.eval(`document.querySelector(${JSON.stringify(row)}).scrollIntoView({ block: "center" })`);
      await clickSettled(p, row, "");
      await sleep(300);
    }
  };
  const upTo = async (folder) => {
    while ((await words("[data-files-head] h3")) !== folder) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(300);
    }
  };
  /** *All files* opened from the kinds, and the ROM's drive in it: milliseconds from the first press until the drives are
   *  there, and until the ROM's first folders are. */
  const openRom = () =>
    p.eval(`(async () => {
      const from = performance.now();
      const seen = async (selector) => {
        while (!document.querySelector(selector)) await new Promise((ok) => requestAnimationFrame(ok));
        return Math.round(performance.now() - from);
      };
      document.querySelector('[data-files-kind="all"]').click();
      const drives = await seen('li[data-folder="${ROM}"] [data-row]');
      document.querySelector('li[data-folder="${ROM}"] [data-row]').click();
      return { drives, rom: await seen('li[data-folder="System"]') };
    })()`);
  const rows = () => p.eval(`[...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label"))`);
  const folders = () => p.eval(`[...document.querySelectorAll("li[data-folder]")].map((l) => l.dataset.folder)`);
  /** What the page says while the card is changed, and the phone on and running after it. */
  const changed = async (name) => {
    const said = [];
    let off = false;
    await until(
      async () => {
        const now = await words("[data-card-doing]");
        if (now !== null && said.at(-1) !== now) said.push(now);
        if (now?.startsWith("Phone off") && !off) {
          off = true;
          await shot(`${name}-off`);
        }
        return said.length > 0 && now === null ? true : null;
      },
      600000,
      `${name}: the card changed`,
    );
    await until(async () => ((await state(p)).phone.state === "running" ? true : null), 120000, "the phone running");
    await ran(3000);
    if (!(await state(p)).phone.powered) throw new Error(`${name}: the phone is off`);
    return said;
  };
  /** From the idle screen to the card in the phone's File manager; `there` is run on the first of its two memories. */
  const toTheCard = async (there = async () => {}) => {
    await menuAway(p);
    await ran(TO_IDLE_MS);
    await press("menu");
    await shot("main-menu");
    for (const k of toTheFiles(phone)) await press(k);
    await shot("tools");
    await press("select");
    await there();
    await press("right");
    await ran(2000);
    return screen(p);
  };
  /** What the page lists under *Apps and games*, by name: a file on the card, and an app installed. */
  const apps = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="apps"]', "");
    await read();
    await sleep(500);
    return rows();
  };
  const names = files.map((f) => basename(f));
  const app = names[2];
  /** The card with everything on it, as the phone's File manager shows it, and with the two at its top gone. */
  let full = null;
  let bare = null;
  await step("new-phone", async () => {
    await start();
    await ran(30_000);
    for (const [k, ms] of [
      ["lsk", 4000],
      ["lsk", 22_000],
      ["rsk", 1500],
      ["end", 3000],
    ]) {
      await press(k, true);
      await ran(ms);
    }
    // the phone sets its clock once more, and stores it: restarted before that, it asks for the time again
    await ran(CLOCK_KEPT_MS);
    await shot("idle");
  });
  await step("kinds", async () => {
    await toKinds();
    await shot("kinds");
    if (!(await has("[data-files-head] [data-add-files]"))) throw new Error("no Add files… at the kinds");
    // the first time, so that the drives are read for it
    const first = await openRom();
    await upTo("All files");
    if (!(await has(`li[data-folder="${CARD}"]`))) throw new Error("no card beside the phone's drives");
    await sleep(300);
    await shot("all-files");
    await toKinds();
    await clickSettled(p, '[data-files-kind="pictures"]', "");
    await sleep(500);
    await shot("pictures");
    await toKinds();
    await clickSettled(p, '[data-files-kind="sounds"]', "");
    await read();
    await sleep(500);
    await shot("sounds");
    // the phone's own files are deleted on the phone
    if (await has("[data-delete-file]")) throw new Error("a Delete… on a file, with nothing on the card");
    return { first };
  });
  await step("added", async () => {
    await toKinds();
    await add();
    await until(() => has("[data-card-add-ask]"), 10000, "the question");
    await sleep(400);
    await shot("ask");
    await clickSettled(p, "[data-card-add-go]", "");
    const said = await changed("added");
    const put = await words("[data-card-put]");
    await shot("put");
    const whole = `4 files are on the memory card. To install ${app}, open it on the phone: Menu › Tools › File mngr., then press right to reach the memory card.`;
    if (put !== whole) throw new Error(`where they are: ${put}`);
    await toCard();
    await shot("card");
    const top = await rows();
    if (!names.slice(2).every((x) => top.includes(x))) throw new Error(`at the card's top: ${top.join(", ")}`);
    const homes = await folders();
    if (!HOMES.every((x) => homes.includes(x))) throw new Error(`the card's folders: ${homes.join(", ")}`);
    // what counts as being written since the phone's start no longer does after a while, by itself
    const writing = () =>
      p.eval(
        `[...document.querySelectorAll("li[data-file]")].filter((l) => l.textContent.includes("Being written")).map((l) => l.getAttribute("aria-label"))`,
      );
    const [first, from] = [await writing(), (await state(p)).phone.guest_ms];
    await until(async () => ((await writing()).length === 0 ? true : null), 180000, "nothing being written any more");
    const settled = { first, after_ms: (await state(p)).phone.guest_ms - from };
    await sleep(300);
    await shot("card-settled");
    return { said, put, top, folders: homes, settled };
  });
  await step("in-the-file-manager", async () => {
    let memory = null;
    full = await toTheCard(async () => {
      // what the phone says of its memory, and what the page does at the same moment
      await press("lsk");
      for (const k of phone.memory) await press(k);
      await shot("memory-chosen");
      await press("select");
      // (a list that ends stands at its last line)
      for (const k of phone.free) await press(k, true);
      await shot("memory-on-the-phone");
      await toKinds();
      await clickSettled(p, '[data-files-kind="all"]', "");
      await read();
      memory = await words("[data-memory-free]");
      await p.eval(`document.querySelector("[data-memory-free]").scrollIntoView({ block: "center" })`);
      await sleep(300);
      await shot("memory-on-the-page");
      await menuAway(p);
      await press("lsk");
    });
    await shot("file-manager");
    // what was put there opens on the phone: the picture in its viewer, the app in its installer
    for (const k of ["select", "select"]) await press(k);
    await ran(5000);
    await shot("picture-open");
    for (const k of ["rsk", "rsk", ...phone.app]) await press(k);
    await shot("app-chosen");
    await press("select");
    await ran(4000);
    await shot("app-asked");
    for (let k = 0; k < INSTALLS; k++) {
      await press("lsk");
      await ran(4000);
    }
    await shot("app-installing");
    await ran(8000);
    await press("end", true);
    // on the card, and in the phone's memory
    const both = await apps();
    await shot("app-installed");
    if (both.length !== 2 || both.filter((x) => x === app).length !== 1)
      throw new Error(`the apps after installing: ${both.join(", ")}`);
    return { memory, apps: both };
  });
  await step("drives", async () => {
    await toKinds();
    const opened = await openRom();
    await shot("rom");
    if (await has("[data-files-head] [data-add-files]")) throw new Error("Add files… in the ROM's drive");
    await upTo("All files");
    await sleep(300);
    await shot("drives");
    const drives = await p.eval(
      `[...document.querySelectorAll("li[data-folder]")].map((l) => l.innerText.replace(/\\s+/g, " ").trim())`,
    );
    await into(OWN, "System");
    await shot("system");
    await into("Data");
    await shot("system-data");
    // the folder's files with those of the folders in it, by their paths in it, as the page lists them
    const listed = async (name) => {
      const here = await rows();
      for (const f of await folders()) {
        await into(f);
        here.push(...(await listed(f)).map((x) => `${f}/${x}`));
        await upTo(name);
      }
      return here;
    };
    let own = await listed("Data");
    const [folder, some, card] = [[], [], []];
    // the phone runs, and may write between the list and the save: saved again until the list after it is the one before
    for (let n = 0, same = false; saved && !same && n < 5; n++) {
      await clickSettled(p, "[data-save-all]", "");
      folder.splice(0, folder.length, ...zipEntries(await saved(".zip")));
      const before = own;
      own = await listed("Data");
      same = JSON.stringify(own) === JSON.stringify(before);
    }
    if (saved) {
      // a file that a computer would act on has `.bin` after its name
      const is = (name, x) => name.endsWith(`/${x}`) || name.endsWith(`/${x}.bin`);
      const missing = own.filter((x) => !folder.some((e) => is(`/${e.name}`, x)));
      if (folder.length !== own.length || missing.length > 0)
        throw new Error(`System/Data: ${folder.length} of ${own.length} files saved, without ${missing.join(", ")}`);
    }
    await upTo("All files");
    await into(ROM, "System", "Apps");
    await shot("rom-apps");
    await upTo("System");
    await into("Libs");
    const three = (await rows()).slice(0, 3);
    for (const x of three)
      await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(x)}] [data-slot="checkbox"]`, "");
    await sleep(300);
    await shot("rom-libs");
    if (saved) {
      await clickSettled(p, "[data-save-chosen]", "");
      some.push(...zipEntries(await saved(".zip")));
      await sleep(500);
      await shot("rom-libs-saved");
      const found = some.filter((e) => image.indexOf(e.data) >= 0).map((e) => basename(e.name));
      if (some.length !== 3 || !three.every((x) => found.includes(x)))
        throw new Error(`of Z: only ${found.join(", ")} as the flash image has them`);
    }
    await toCard();
    await into(HOMES[0]);
    await shot("card-images");
    if (saved) {
      await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(names[0])}] [data-save-file]`, "");
      card.push(await saved(names[0]));
      if (!card[0].equals(readFileSync(files[0]))) throw new Error(`${names[0]}: saved with other bytes`);
    }
    await upTo("All files");
    await p.eval(`document.querySelector("[data-list-tools] input").focus()`);
    await p.send("Input.insertText", { text: "cal" });
    await sleep(800);
    await shot("found");
    const found = await rows();
    if (found.length === 0 || !found.every((x) => x.toLowerCase().includes("cal")))
      throw new Error(`found for "cal": ${found.join(", ")}`);
    await clickSettled(p, "[data-list-tools] button[aria-label='Clear the search']", "");
    return {
      opened,
      drives,
      own,
      saved: folder.map((e) => [e.name, e.data.length]),
      rom: some.map((e) => [e.name, e.data.length]),
      card: card.map((x) => [names[0], x.length]),
      found,
    };
  });
  await step("deleted", async () => {
    await toCard();
    for (const x of names.slice(2)) {
      await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(x)}] [data-slot="checkbox"]`, "");
    }
    await sleep(300);
    await clickSettled(p, "[data-delete-chosen]", "");
    await until(() => has("[data-delete-ask]"), 10000, "the delete's question");
    await sleep(400);
    await shot("delete-ask");
    await clickSettled(p, "[data-delete-ask] button", "Switch off and delete");
    const said = await changed("deleted");
    await read();
    const left = await rows();
    await shot("deleted");
    if (names.slice(2).some((x) => left.includes(x))) throw new Error(`still on the card: ${left.join(", ")}`);
    // the app stays installed, and the phone finds neither file either
    const installed = await apps();
    await shot("app-stays");
    if (installed.length !== 1 || installed[0] === app)
      throw new Error(`the apps after deleting: ${installed.join(", ")}`);
    bare = await toTheCard();
    await shot("file-manager-after");
    if (bare === full) throw new Error("the phone's File manager shows the card as before");
    await press("end", true);
    return { said, left, apps: installed };
  });
  await step("folder", async () => {
    await toCard();
    await clickSettled(p, "[data-new-folder]", "");
    await until(() => has("[data-new-folder-go]"), 10000, "the folder's name asked");
    await p.eval(`document.querySelector("[data-new-folder-name]").focus()`);
    await p.send("Input.insertText", { text: MADE });
    await sleep(400);
    await shot("folder-ask");
    await clickSettled(p, "[data-new-folder-go]", "");
    const said = await changed("folder");
    await toCard();
    await shot("folder-made");
    await into(MADE);
    if ((await rows()).length > 0) throw new Error(`in the new folder: ${(await rows()).join(", ")}`);
    await add();
    await until(() => has("[data-card-add-ask]"), 10000, "the question");
    await clickSettled(p, "[data-card-add-go]", "");
    said.push(...(await changed("folder-filled")));
    await toCard();
    await into(MADE);
    await shot("folder-filled");
    const within = await rows();
    if (within.length !== 4 || !names.every((x) => within.includes(x)))
      throw new Error(`in the folder: ${within.join(", ")}`);
    // the phone finds it, and what is in it
    const now = await toTheCard();
    await shot("folder-on-the-phone");
    if (now === bare) throw new Error("the phone's File manager shows no new folder");
    for (const k of phone.last) await press(k);
    await press("select");
    await shot("folder-open-on-the-phone");
    await press("end", true);
    // deleted with all in it
    await toCard();
    await clickSettled(p, `li[data-folder=${JSON.stringify(MADE)}] [data-delete-folder]`, "");
    await until(() => has("[data-delete-folder-ask]"), 10000, "the delete's question");
    await sleep(400);
    await shot("folder-delete-ask");
    const asked = await words("[data-delete-folder-ask]");
    await clickSettled(p, "[data-delete-folder-ask] button", "Switch off and delete");
    said.push(...(await changed("folder-deleted")));
    await toCard();
    await shot("folder-deleted");
    const left = await folders();
    if (left.includes(MADE) || !HOMES.every((x) => left.includes(x)))
      throw new Error(`the card's folders: ${left.join(", ")}`);
    const after = await toTheCard();
    await shot("folder-gone-on-the-phone");
    if (after === now) throw new Error("the phone's File manager still shows the folder");
    await press("end", true);
    return { said, within, asked, left, as_before: after === bare };
  });
  await step("no-card", async () => {
    await menuSection(p, "actions");
    await clickSettled(p, '[data-section-body="actions"] button', "Memory card…");
    await until(() => has("[data-card-out]"), 10000, "the card in Memory card…");
    await clickSettled(p, "[data-card-out]", "");
    await until(() => has('[data-card-in=""]'), 300000, "the card out");
    await clickSettled(p, '[role="dialog"] button', "Close");
    await toKinds();
    await clickSettled(p, "[data-files-head] [data-add-files]", "");
    await until(() => has("[data-card-none-ask]"), 10000, "that there is none");
    await sleep(400);
    await shot("no-card");
    return { said: await words("[data-card-none-ask]") };
  });
  return { ok: steps.length === 8 && steps.every((s) => s.ok), device, steps };
}
