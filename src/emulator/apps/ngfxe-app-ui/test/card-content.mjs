// SPDX-License-Identifier: MPL-2.0
// *Phone content* of a phone that takes files on its memory card alone (a 7610, a 6600), as a person uses it: e2e.mjs's
// `card-content` scene in the web app (on a page that offers the models still being brought up; `--die`), in a
// desktop's window and an iPhone's (`--devices desktop,iphone`), and desktop-e2e.mjs's in the desktop app
// (`cardContentWalk`). A new phone instance with its empty card, its first start's questions answered; its kinds and
// *All files*; four files (`--card-files PICTURE,TONE,APP,TEXT`) added from the kinds (asked, the phone off, the card
// written, the phone on again) and said to be there with the way to them; each in its kind's folder of the card, the
// app and the text at its top; the phone's own File manager opened on the card by the way the page names, the picture
// opened there and the app asked for; its drives (*All files*): how long until they and the files of its ROM are there,
// a folder of the system on C: and one on Z:, and files saved from each, those of Z: found byte by byte in the flash
// image and the card's the file that was added; the two at the top deleted in one switching off; the card taken out,
// and *Add files…* saying that there is none. The phone must be on and running after each change. A shot after each
// step (`--shots DIR`: PNGs by the device, and `card-content.json` with what the page said).

import { readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  key,
  keyCentre,
  menuAway,
  menuSection,
  PHONE_KEYS,
  powerOn,
  state,
  untilMachine,
} from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const DEVICES = {
  desktop: { extra: ["--window-size=1440,900"] },
  iphone: { viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } },
};
/** How long the phone runs to its idle screen after a start, ms of its own time. */
const TO_IDLE_MS = 45_000;
/** How long after its first start's questions the phone has stored its clock, ms of its own time. */
const CLOCK_KEPT_MS = 75_000;
/** The bytes of a 7610's and of a 6600's flash image, and how far down the phone's main menu the folder Tools is; it is the
 *  row's second. */
const TO_TOOLS = { [40 << 20]: 6, [32 << 20]: 5 };
/** The keys from the idle screen to the phone's File manager (`Menu › Tools › File mngr.`), and from there to its *Memory
 *  details*: the third of its options from the last. The memory in use and free are the last of what they list, closed
 *  with OK. */
const toTheFiles = (length) => ["menu", ...Array(TO_TOOLS[length]).fill("down"), "right", "select", "down", "select"];
const TO_THE_MEMORY = ["lsk", "up", "up", "up"];
/** On the card in File manager, *Images* at its top: the picture opened, and back; the list's last two are the app and the
 *  text. */
const TO_THE_PICTURE = ["select", "select"];
const TO_THE_APP = ["rsk", "rsk", "up", "up"];
/** The keys that open something, and how long the phone takes to draw it, ms of its own time. */
const OPENS = { menu: 4000, select: 3000 };
/** The card's folders the picture and the tone go into, by the names the phone gives them. */
const HOMES = ["Images", "Sounds"];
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
  if (!(length in TO_TOOLS)) throw new Error("card-content: no 7610's or 6600's flash image");
  if (files?.length !== 4) throw new Error("card-content: --card-files PICTURE,TONE,APP,TEXT");
  const steps = [];
  let n = 0;
  const shot = async (name) => {
    if (!shots) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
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
  // the Menu key has none on a PC's keyboard: pressed on the phone's face
  const press = async (name) => {
    const k = PHONE_KEYS[name];
    const c = k ? null : await keyCentre(p, name);
    if (!k && !c) throw new Error(`no key ${name}`);
    const push = (down) =>
      k
        ? key(p, k, down)
        : p.send("Input.dispatchMouseEvent", {
            type: down ? "mousePressed" : "mouseReleased",
            x: c.x,
            y: c.y,
            button: "left",
            clickCount: 1,
          });
    await push(true);
    await ran(120);
    await push(false);
    await ran(OPENS[name] ?? 1500);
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
  const rows = () => p.eval(`[...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label"))`);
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
  const names = files.map((f) => basename(f));
  const app = names[2];
  await step("new-phone", async () => {
    await start();
    await ran(30_000);
    for (const [k, ms] of [
      ["lsk", 4000],
      ["lsk", 22_000],
      ["rsk", 1500],
      ["end", 3000],
    ]) {
      await press(k);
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
    await clickSettled(p, '[data-files-kind="all"]', "");
    await until(() => has(`li[data-folder="${CARD}"]`), 10000, "the card beside the phone's drives");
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
    const folders = await p.eval(`[...document.querySelectorAll("li[data-folder]")].map((l) => l.dataset.folder)`);
    if (!HOMES.every((x) => folders.includes(x))) throw new Error(`the card's folders: ${folders.join(", ")}`);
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
    return { said, put, top, folders, settled };
  });
  await step("in-the-file-manager", async () => {
    await menuAway(p);
    await ran(TO_IDLE_MS);
    for (const k of toTheFiles(length).slice(0, -1)) await press(k);
    await shot("tools");
    await press("select");
    // what the phone says of its memory, and what the page does at the same moment
    for (const k of TO_THE_MEMORY) await press(k);
    await shot("memory-chosen");
    await press("select");
    await press("up");
    await shot("memory-on-the-phone");
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    await read();
    const memory = await words("[data-memory-free]");
    await p.eval(`document.querySelector("[data-memory-free]").scrollIntoView({ block: "center" })`);
    await sleep(300);
    await shot("memory-on-the-page");
    await menuAway(p);
    await press("lsk");
    await press("right");
    await ran(2000);
    await shot("file-manager");
    // what was put there opens on the phone: the picture in its viewer, the app in its installer
    for (const k of TO_THE_PICTURE) await press(k);
    await ran(5000);
    await shot("picture-open");
    for (const k of TO_THE_APP) await press(k);
    await shot("app-chosen");
    await press("select");
    await ran(5000);
    await shot("app-open");
    await press("rsk");
    await press("end");
    return { memory };
  });
  await step("drives", async () => {
    await toKinds();
    // the drives, and the first folders of the ROM's, in milliseconds from the press on All files
    const opened = await p.eval(`(async () => {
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
    const own = await rows();
    const [folder, some, card] = [[], [], []];
    if (saved) {
      await clickSettled(p, "[data-save-all]", "");
      folder.push(...zipEntries(await saved(".zip")));
      if (folder.length !== own.length) throw new Error(`System/Data: ${folder.length} of ${own.length} files saved`);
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
    return { opened, drives, own, saved: folder.map((e) => e.name), rom: some.map((e) => [e.name, e.data.length]) };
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
    return { said, left };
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
  return { ok: steps.length === 7 && steps.every((s) => s.ok), device, steps };
}
