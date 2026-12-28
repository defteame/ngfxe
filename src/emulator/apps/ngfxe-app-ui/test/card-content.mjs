// SPDX-License-Identifier: MPL-2.0
// *Phone content* of a phone that takes files on its memory card alone (a 6600), as a person uses it: e2e.mjs's
// `card-content` scene in the web app (`--die`), in a
// desktop's window and an iPhone's (`--devices desktop,iphone`), and desktop-e2e.mjs's in the desktop app
// (`cardContentWalk`). A new phone instance with its empty card, brought to its first idle screen; its kinds and
// *All files*; four files (`--card-files PICTURE,TONE,APP,TEXT`) added from the kinds (asked, the phone off, the card
// written, the phone on again) and said to be there with the way to them; each in its kind's folder of the card, the
// app and the text at its top; the phone's own File manager opened on the card by the way the page names, the picture
// opened there and the app installed into the phone's memory, so that the page lists it beside its file; its drives
// (*All files*): how long until they and the files of its ROM are there, a folder of the system on C: and one on Z:,
// and files saved from each, those of Z: found byte by byte in the flash image and the card's the file that was added;
// the two at the top deleted in one switching off, gone from the page and from the phone's File manager, the installed
// app still there; a folder made at the card's top, the four files added into it, and opened in the phone's File manager,
// then deleted with all in it, and gone from there too; the card taken out, and *Add files…* saying that there is none.
// The phone must be on and running after each change.
//
// A 7610 is reached over its USB cable, which the page puts in by itself: the same walk, but the four go to the card's top
// from the card's folder, and they, the two deleted and the folder made, filled and deleted leave the phone on all along.
// What its kinds take is `usb-cable`'s (`./usb-cable.mjs`), and without a card they still take files.
//
// A 6230 takes files over its cable too and has no drives and no File manager: the same walk but for those steps. The
// picture, the tone and the app go over the cable from the kinds, each into its own; the four files go onto the card from
// the card's folder; from both places the picture is opened in the phone's Gallery, and what its screen shows is held to
// the file; the two are deleted over the cable, the phone on all along; and at the end a call comes in, is answered on
// the phone and is hung up. In the desktop app the first call brings the app's own question for the microphone: it is
// answered with *Don't allow*, the call goes on, and the question does not come again in it.
//
// A shot after each step (`--shots DIR`: PNGs by the device, and `card-content.json` with what the page said).

import { readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  firstIdle,
  menuAway,
  menuSection,
  powerOn,
  screen,
  screenMoved,
  SETTINGS_NOTE,
  state,
  step as menuKey,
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
/** How long after its first start a phone has stored its clock, ms of its own time: restarted before that, one that was
 *  asked for the time asks again. */
const CLOCK_KEPT_MS = 136_000;
/** The drives, as *All files* names them. */
const [OWN, CARD, ROM] = ["Phone memory (C:)", "Memory card (E:)", "Built-in files (Z:)"];
/** How long after its start a phone on the network has its operator's settings note up, ms of its own time: it comes 15 s
 *  after the phone first registers. */
const NOTE_UP_MS = 90_000;
/** The phones by the bytes of their flash image, and the keys on the way to the card in them. `card`: its name among *All
 *  files*. A 7610 and a 6600, through their File manager: `tools`: how
 *  far down the main menu the folder Tools is, the second of its row. `memory`: from the first of File manager's options to
 *  *Memory details*, and `free`: from the first line of those to the last, the free memory. `picture`: on the card,
 *  from its first folder to the picture put there, opened; `app`: from that to the app; and `last`: from the first folder
 *  to one after the phone's own four. A 7610's lists go round, a 6600's end. A 7610 is reached over `usb`, its card too,
 *  while it runs. A 6230 (its NOR), which takes files over its `cable` too: `graphics`, the keys from the first row of its
 *  Gallery, the memory card, to the pictures that came over the cable. */
const PHONES = {
  [16 << 20]: { card: "Memory card", cable: true, graphics: ["down", "down", "down", "down", "select"] },
  [40 << 20]: {
    card: CARD,
    usb: true,
    tools: 6,
    memory: ["up", "up", "up"],
    free: ["up"],
    picture: ["up", "up", "select"],
    app: ["rsk", "up"],
    last: ["up", "up", "up"],
  },
  [32 << 20]: {
    card: CARD,
    tools: 5,
    memory: Array(7).fill("down"),
    free: Array(10).fill("down"),
    picture: ["select", "select"],
    app: ["rsk", "rsk", ...Array(4).fill("down")],
    last: Array(4).fill("down"),
  },
};
/** What the page says after an app went onto the card of a 6600, whose menu can show it under a number: under the way to
 *  it, that Bluetooth installs it better, with the button for it while the phone runs, and what puts a number right. */
const NUMBERED = [
  "Installing over Bluetooth works better on this phone.",
  "Install content…",
  "If the menu shows a number instead of the app's name, restart the phone.",
];
/** The furthest a picture on the phone's screen is from its file (`offPicture`): a list of files is over 90 from it. */
const SAME_PICTURE = 40;
/** How far what the phone's screen shows is from the picture in `file`, laid across it at the height where it fits best:
 *  the mean difference of a colour, 0 to 255. */
const offPicture = async (p, file) =>
  p.eval(`(async () => {
    const small = async (data) => {
      const image = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))]));
      const [w, h] = [32, Math.round((32 * image.height) / image.width)];
      const pen = new OffscreenCanvas(w, h).getContext("2d");
      pen.imageSmoothingQuality = "high";
      pen.drawImage(image, 0, 0, w, h);
      return pen.getImageData(0, 0, w, h);
    };
    const shown = await small(${JSON.stringify(await screen(p))});
    const wanted = await small(${JSON.stringify(readFileSync(file).toString("base64"))});
    let best = 255;
    for (let from = 0; from + wanted.data.length <= shown.data.length; from += 4 * shown.width) {
      let off = 0;
      for (let i = 0; i < wanted.data.length; i++) off += Math.abs(shown.data[from + i] - wanted.data[i]);
      best = Math.min(best, off / (wanted.data.length * 0.75));
    }
    return Math.round(best);
  })()`);
/** The keys from the idle screen to File manager's place in the menu (`Menu › Tools › File mngr.`), after the menu key. */
const toTheFiles = ({ tools }) => [...Array(tools).fill("down"), "right", "select", "down"];
/** The keys that open something, and how long the phone may take to draw it, ms of its own time: the menu's first time after
 *  a start takes the longest, and keys before it stands are lost. */
const OPENS = { menu: 15_000, select: 5000 };
/** The card's folders the picture and the tone go into, by the names the phone gives them. */
const HOMES = ["Images", "Sounds"];
/** The folder made on the card: the last there by its name. */
const MADE = "Weekend";
/** The installer's questions, each answered by the left soft key: install it, *Continue*, untrusted, and the memory. A 7610
 *  and a 6600 then refuse an app whose class files are stored in its .jar and not compressed: *Authorisation failed*. */
const INSTALLS = 4;
/** The desktop app's own question for this computer's microphone (`MediaAccessDialog.tsx`): it comes the first time a
 *  phone uses one, over the page. In a browser the browser asks. */
const MIC_QUESTION = '[role="alertdialog"][data-media-question="mic"]';
/** The longest a few small files, or a delete, take over a cable, ms of the phone's own time. */
const CABLE_MS = 180_000;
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
        add: (some = files) => p.setFiles("ngfxe_add", some),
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
 *  `files` (a picture, a tone, an app, a text), or some of them, to the *Add files…* shown; `saved` waits for the bytes of
 *  the next file saved whose name ends so, and `image` is the flash image they are held to (without them nothing is
 *  saved). */
export async function cardContentWalk(p, { device, length, files, shots, start, add, image, saved }) {
  const phone = PHONES[length];
  if (!phone) throw new Error("card-content: no 7610's, 6600's or 6230's flash image");
  if (files?.length !== 4) throw new Error("card-content: --card-files PICTURE,TONE,APP,TEXT");
  const steps = [];
  let asked = 0;
  let n = 0;
  const shot = async (name) => {
    if (!shots) return;
    const taken = () => p.send("Page.captureScreenshot", { format: "png" });
    // a busy computer may draw nothing for longer than a command waits: asked once more, the picture is not what is tried
    const { data } = await taken().catch(taken);
    writeFileSync(join(shots, `${device}-${String(++n).padStart(2, "0")}-${name}.png`), Buffer.from(data, "base64"));
  };
  const step = async (name, f) => {
    asked++;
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
  /** A step of a phone that takes files on its card alone, and one of a phone that takes them over its cable too. */
  const not = async () => {};
  const [byCard, byCable] = phone.cable ? [not, step] : [step, not];
  const byCardAlone = phone.usb ? not : byCard;
  const has = (selector) => p.eval(`!!document.querySelector(${JSON.stringify(selector)}) || null`);
  const wordsOf = (selector) =>
    `(document.querySelector(${JSON.stringify(selector)})?.textContent.replace(/\\s+/g, " ").trim() ?? null)`;
  const words = (selector) => p.eval(wordsOf(selector));
  /** What stands in the box of the files put on the card, its paragraphs and its button one by one. */
  const putLines = () =>
    p.eval(
      `[...document.querySelectorAll("[data-card-put] :is(p, button)")].map((e) => e.textContent.replace(/\\s+/g, " ").trim()).filter((x) => x !== "")`,
    );
  /** On any other phone nothing is said of a number, nor of a better way. */
  const notNumbered = async () => {
    const page = await p.eval(`document.body.textContent`);
    const said = NUMBERED.filter((x, i) => i !== 1 && page.includes(x));
    if ((await putLines()).includes(NUMBERED[1])) said.push(NUMBERED[1]);
    if (said.length > 0) throw new Error(`said of a phone that has the names: ${said.join(" | ")}`);
  };
  /** From here on the page writes down itself what it says while the card is changed (`changed`): on a fast PC that
   *  stands shorter than the time between two looks. */
  const noteSaid = () =>
    p.eval(`(() => {
      window.__cardSaid = [];
      const look = () => {
        const now = ${wordsOf("[data-card-doing]")};
        if (now !== null && window.__cardSaid.at(-1) !== now) window.__cardSaid.push(now);
      };
      new MutationObserver(look).observe(document.body, { childList: true, subtree: true, characterData: true });
    })()`);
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
    // (the keyboard stands on a row of the page's list, whose Enter opens it: back to the phone, as a click on it does)
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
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
    await into(phone.card);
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
    let off = false;
    const said = await until(
      async () => {
        const { all, now } = await p.eval(`({ all: window.__cardSaid, now: ${wordsOf("[data-card-doing]")} })`);
        if (now?.startsWith("Phone off") && !off) {
          off = true;
          await shot(`${name}-off`);
        }
        return all.length > 0 && now === null ? all : null;
      },
      600000,
      `${name}: the card changed`,
    );
    await p.eval("void (window.__cardSaid = [])");
    await until(async () => ((await state(p)).phone.state === "running" ? true : null), 120000, "the phone running");
    await ran(3000);
    if (!(await state(p)).phone.powered) throw new Error(`${name}: the phone is off`);
    return said;
  };
  /** The page's menu away and the phone at its idle screen, its keys the phone's own. */
  const toIdle = async () => {
    await menuAway(p);
    // (a button pressed last takes the space bar, which is the phone's middle key, for itself)
    await p.eval("document.activeElement?.blur()");
    await ran(TO_IDLE_MS);
  };
  /** From the idle screen into the phone's Gallery, on its first row, the memory card. */
  const toGallery = async () => {
    await toIdle();
    // the fifth of the menu by its number, which the menu takes in its first moments alone: later it is a digit dialled
    await menuKey(p, "select");
    await menuKey(p, "5");
    await press("select");
  };
  /** From the idle screen to the card in the phone's File manager (`there` is run on the first of its two memories), or in
   *  its Gallery. */
  const toTheCard = async (there = async () => {}) => {
    if (phone.cable) {
      await toGallery();
      await press("select");
      return screen(p);
    }
    await toIdle();
    // the screen saver off first: a menu key let go while it stands is lost now and then
    await press("end", true);
    await ran(2000);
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
  /** To the idle screen from the card in File manager, or from a folder `within` it. File manager is ended first (*Exit*)
   *  where the phone stays on between two looks: left by the end key it comes back where it stood. */
  const away = async (within = 0) => {
    if (phone.usb) for (let k = 0; k <= within; k++) await press("rsk");
    await press("end", true);
  };
  /** The picture opened in a folder of the phone's Gallery, whose first row is chosen: the phone lists a folder's `inner`
   *  folders, then its `files` by name. Returns how far the screen is from the picture. */
  const opened = async (inner, listed) => {
    const order = listed.map((x) => x.toLowerCase()).sort();
    for (let k = inner + order.indexOf(names[0].toLowerCase()); k > 0; k--) await press("down");
    await shot("picture-chosen");
    await press("select");
    await ran(4000);
    await shot("picture-open");
    const off = await offPicture(p, files[0]);
    if (off > SAME_PICTURE) throw new Error(`the phone shows another picture than ${names[0]}: ${off} from it`);
    await press("end", true);
    return off;
  };
  /** The files listed where the page stands, once `some` are among them. */
  const holds = (some, what) =>
    until(
      async () => {
        const now = await rows();
        return some.every((x) => now.includes(x)) ? now : null;
      },
      180000,
      what,
    );
  /** The card changed over a cable: what the page says until `done`, the phone on throughout. */
  const changedRunning = async (what, done) => {
    const said = [];
    await untilMachine(
      p,
      async (s) => {
        const now = (await words("[data-files-saving]")) ?? (await words("[data-card-doing]"));
        if (now !== null && said.at(-1) !== now) said.push(now);
        if (s?.phone.state === "running" && s.phone.powered === false) throw new Error("the phone switched itself off");
        if (now?.includes("off")) throw new Error(`the phone is to be switched off for it: ${now}`);
        return now === null && (await done()) ? true : null;
      },
      what,
      { guest: CABLE_MS, wall: WALL_MS },
    );
    return said;
  };
  /** The four files in the folder shown, over the USB cable. */
  const addedRunning = async () => {
    const before = ((await state(p)).content.items ?? []).length;
    await add();
    const items = await untilMachine(
      p,
      async (s) => {
        const all = (s?.content.items ?? []).slice(before);
        const bad = all.find((i) => ["refused", "failed", "cancelled"].includes(i.stage));
        if (bad) throw new Error(`${bad.title}: ${bad.stage}: ${bad.words}`);
        return all.length === 4 && all.every((i) => i.stage === "installed") ? all : null;
      },
      "the four over the USB cable",
      { guest: CABLE_MS, wall: WALL_MS },
    );
    // a file put into a folder is saved there, the app's too: nothing has installed it
    const other = items.find((i) => !i.words.startsWith("Saved in "));
    if (other) throw new Error(`${other.title} was put into a folder, and the page says: ${other.words}`);
    return items.map((i) => [i.title, i.route, i.words]);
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
  /** Whether files of the card are deleted while the phone runs. */
  const running = phone.cable || phone.usb;
  /** The apps in the phone's memory after one went there over the cable. */
  let had = [];
  /** The card with everything on it, as the phone shows it, and with the two at its top gone. */
  let full = null;
  let bare = null;
  await step("new-phone", async () => {
    await start();
    await noteSaid();
    if (phone.cable) {
      // its operator's settings kept, so that their note is over no later screen
      await ran(NOTE_UP_MS);
      await shot("note");
      for (const keys of SETTINGS_NOTE["RH-12"]) for (const k of keys) await press(k);
      await ran(5000);
      await press("end", true);
      await shot("idle");
      return;
    }
    const asked = await firstIdle(p, { press: (k) => press(k, true), ran, settled: CLOCK_KEPT_MS });
    await shot("idle");
    return { asked };
  });
  await step("kinds", async () => {
    await toKinds();
    await shot("kinds");
    if (!(await has("[data-files-head] [data-add-files]"))) throw new Error("no Add files… at the kinds");
    // the first time, so that the drives are read for it
    const first = phone.cable ? null : await openRom();
    if (phone.cable) await clickSettled(p, '[data-files-kind="all"]', "");
    else await upTo("All files");
    if (!(await has(`li[data-folder="${phone.card}"]`))) throw new Error("no card beside the phone's own files");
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
    // the phone's own files are deleted on the phone, where the card alone takes files
    if (!phone.cable && !phone.usb && (await has("[data-delete-file]")))
      throw new Error("a Delete… on a file, with nothing on the card");
    return { first };
  });
  await byCable("over-the-cable", async () => {
    const before = await apps();
    await toKinds();
    await add(files.slice(0, 3));
    const from = (await state(p)).phone.guest_ms;
    const items = await untilMachine(
      p,
      async (s) => {
        const all = s?.content.items ?? [];
        const bad = all.find((i) => ["refused", "failed", "cancelled"].includes(i.stage));
        if (bad) throw new Error(`${bad.title}: ${bad.stage}: ${bad.words}`);
        return all.length === 3 && all.every((i) => i.stage === "installed") ? all : null;
      },
      "the three over the cable",
      { guest: CABLE_MS, wall: WALL_MS },
    );
    const took_ms = (await state(p)).phone.guest_ms - from;
    await shot("installed");
    if (!items.every((i) => i.route?.endsWith(" (cable)")))
      throw new Error(`not over the cable: ${items.map((i) => i.route).join(", ")}`);
    // each in its kind, by itself
    const inKind = async (kind, name) => {
      await toKinds();
      await clickSettled(p, `[data-files-kind="${kind}"]`, "");
      await until(async () => (await rows()).includes(name) || null, 180000, `${name} among the ${kind}`);
      await sleep(500);
      await shot(`${kind}-on-the-phone`);
    };
    await inKind("photos", names[0]);
    await inKind("sounds", names[1]);
    had = await until(
      async () => {
        const now = await apps();
        return now.length === before.length + 1 ? now : null;
      },
      180000,
      "one app more",
    );
    await shot("apps-on-the-phone");
    // the picture in the phone's own Gallery
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    await into("Gallery", "Graphics");
    const beside = [(await folders()).length, await rows()];
    await toGallery();
    for (const k of phone.graphics) await press(k);
    const off = await opened(...beside);
    if (!(await state(p)).phone.powered) throw new Error("the phone is off");
    return { off, took_ms, items: items.map((i) => [i.title, i.route, i.words]), apps: had };
  });
  await step("added", async () => {
    if (phone.usb) {
      await toCard();
      const items = await addedRunning();
      await shot("put");
      await notNumbered();
      await toCard();
      const top = await holds(names, "the four at the card's top");
      await shot("card");
      return { items, top, folders: await folders() };
    }
    if (phone.cable) await toCard();
    else await toKinds();
    await add();
    await until(() => has("[data-card-add-ask]"), 10000, "the question");
    await sleep(400);
    await shot("ask");
    await clickSettled(p, "[data-card-add-go]", "");
    const said = await changed("added");
    const put = await putLines();
    await shot("put");
    if (phone.cable) {
      await notNumbered();
      // into the folder shown, the card's top
      await toCard();
      const top = await holds(names, "the four at the card's top");
      await shot("card");
      full = await toTheCard();
      await shot("gallery-card");
      return { said, top, off: await opened(0, top) };
    }
    const whole = [
      `4 files are on the memory card. To install ${app}, open it on the phone: Menu › Tools › File mngr., then press right to reach the memory card.`,
      ...NUMBERED,
    ];
    if (put.join("\n") !== whole.join("\n")) throw new Error(`where they are: ${put.join(" | ")}`);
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
  await byCard("in-the-file-manager", async () => {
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
    for (const k of phone.picture) await press(k);
    await ran(5000);
    await shot("picture-open");
    for (const k of phone.app) await press(k);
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
    await away();
    // on the card, and in the phone's memory
    const both = await apps();
    await shot("app-installed");
    if (both.length !== 2 || both.filter((x) => x === app).length !== 1)
      throw new Error(`the apps after installing: ${both.join(", ")}`);
    return { memory, apps: both };
  });
  await byCard("drives", async () => {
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
    if (!phone.usb) await into(HOMES[0]);
    await shot("card-picture");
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
    await clickSettled(p, "[data-delete-ask] button", running ? "Delete" : "Switch off and delete");
    const gone = async () => !(await rows()).some((x) => names.slice(2).includes(x));
    const said = running ? await changedRunning("the two deleted", gone) : await changed("deleted");
    await read();
    const left = await rows();
    await shot("deleted");
    if (names.slice(2).some((x) => left.includes(x))) throw new Error(`still on the card: ${left.join(", ")}`);
    // the app stays installed, and the phone finds neither file either
    const installed = await apps();
    await shot("app-stays");
    if (phone.cable ? installed.length !== had.length : installed.length !== 1 || installed[0] === app)
      throw new Error(`the apps after deleting: ${installed.join(", ")}`);
    bare = await toTheCard();
    await shot("file-manager-after");
    if (bare === full) throw new Error("the phone shows the card as before");
    await away();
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
    const said = phone.usb
      ? await changedRunning("the folder made", async () => (await folders()).includes(MADE))
      : await changed("folder");
    await toCard();
    await shot("folder-made");
    await into(MADE);
    if ((await rows()).length > 0) throw new Error(`in the new folder: ${(await rows()).join(", ")}`);
    if (phone.usb) await addedRunning();
    else {
      await add();
      await until(() => has("[data-card-add-ask]"), 10000, "the question");
      await clickSettled(p, "[data-card-add-go]", "");
      said.push(...(await changed("folder-filled")));
    }
    await toCard();
    await into(MADE);
    const within = await holds(names, "the four in the folder");
    await shot("folder-filled");
    if (within.length !== 4) throw new Error(`in the folder: ${within.join(", ")}`);
    // the phone finds it, and what is in it
    const now = await toTheCard();
    await shot("folder-on-the-phone");
    if (now === bare) throw new Error("the phone shows no new folder");
    if (!phone.cable) {
      for (const k of phone.last) await press(k);
      await press("select");
      await shot("folder-open-on-the-phone");
    }
    await away(1);
    // deleted with all in it
    await toCard();
    await clickSettled(p, `li[data-folder=${JSON.stringify(MADE)}] [data-delete-folder]`, "");
    await until(() => has("[data-delete-folder-ask]"), 10000, "the delete's question");
    await sleep(400);
    await shot("folder-delete-ask");
    const asked = await words("[data-delete-folder-ask]");
    await clickSettled(p, "[data-delete-folder-ask] button", phone.usb ? "Delete" : "Switch off and delete");
    const gone = async () => !(await folders()).includes(MADE);
    said.push(...(phone.usb ? await changedRunning("the folder deleted", gone) : await changed("folder-deleted")));
    await toCard();
    await shot("folder-deleted");
    const left = await folders();
    if (left.includes(MADE) || !(phone.cable || HOMES.every((x) => left.includes(x))))
      throw new Error(`the card's folders: ${left.join(", ")}`);
    const after = await toTheCard();
    await shot("folder-gone-on-the-phone");
    if (after === now) throw new Error("the phone still shows the folder");
    await away();
    return { said, within, asked, left, as_before: after === bare };
  });
  await byCardAlone("no-card", async () => {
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
  await byCable("call", async () => {
    await menuSection(p, "actions");
    await clickSettled(p, '[data-section-body="actions"] button', "Incoming call…");
    await clickSettled(p, '[role="dialog"] button', "Call");
    const comes = (call, what) =>
      untilMachine(p, (s) => (s?.phone.call === call ? s : null), what, { guest: 30_000, wall: WALL_MS });
    await comes("ringing", "the phone ringing");
    await ran(3000);
    await shot("ringing");
    // (over a narrow window the menu takes the keys)
    await menuAway(p);
    await tapPhone(p, "send", 200, 0);
    await comes("active", "the call answered");
    await ran(5000);
    await shot("in-the-call");
    // (never allowed: a test does not open a person's own microphone)
    const asked = await words(MIC_QUESTION);
    if (asked !== null) {
      if (!/^Let .+ use your microphone\?/.test(asked)) throw new Error(`asked in the call: ${asked}`);
      await clickSettled(p, `${MIC_QUESTION} button`, "Don't allow");
      await until(async () => ((await has(MIC_QUESTION)) ? null : true), 10000, "the question answered");
      await ran(5000);
      await shot("not-allowed");
      const { phone: now, live } = await state(p);
      if (now.call !== "active") throw new Error(`the call after Don't allow: ${now.call}`);
      if (live.asks.mic.state !== "declined")
        throw new Error(`the microphone after Don't allow: ${live.asks.mic.state}`);
      // a question stands until it is answered, so one that came again is there now
      if (await has(MIC_QUESTION)) throw new Error("asked for the microphone again in the same call");
    }
    await menuSection(p, "actions");
    await clickSettled(p, "button", "hangs up");
    await comes("none", "the call over");
    await ran(3000);
    await shot("after-the-call");
    if (!(await state(p)).phone.powered) throw new Error("the phone is off");
    return { asked };
  });
  return { ok: steps.length === asked && steps.every((s) => s.ok), device, steps };
}
