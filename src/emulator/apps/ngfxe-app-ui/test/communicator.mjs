// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `communicator` scene (`--die`: a 9500's modem image, its DiskOnChip beside it as `final.nand`): a phone that
// opens, as a person first uses it, in a desktop's window. Its two files are picked, a new phone is made and started,
// closed as it is, and opened at once, its start-up assistant answered to the desk; Documents opened by its key, a line
// typed with the computer's keyboard and saved under a name with Ctrl+S, which is the phone's while it is open and saves
// no snapshot; the phone closed, its cover lit by the telephone the start switched on; saved so and started from that
// snapshot, the cover's picture there at once, and opened by the page's button, the document still there; a snapshot
// saved, more typed and the snapshot loaded, which has the line alone; the program left, the phone stopped and started
// again, and the document opened from the program's recent ones, the line as it was typed.
//
// The log of every start is read to its end: a line that a signal processor fell (it met an instruction the model does not
// have, and the phone went on without it) fails the scene, though nothing of it may show.
//
// Every key is one of the computer's, by the character it types or by the built-in key map, held in the phone's own time;
// the line has a minus, which the phone types with Shift and its 6. A picture of the page after each step (`--shots DIR`:
// PNGs, the logs, and `communicator.json` with each step's time on the wall and in the phone).

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import {
  click,
  clickSettled,
  create,
  imageStartTaken,
  isDown,
  key,
  newPhoneDialog,
  phoneMenu,
  powerOn,
  pressWhere,
  runFor,
  sessionLog,
  state,
  stop,
  toModel,
  untilMachine,
} from "./drive.mjs";

const NAME = "My communicator";
const LINE = "hello from the browser - and back";
const TITLE = "hello1";
/** The scene's last step: one that failed ends it. */
const LAST = "found-again";
/** The longest a wait on the machine takes on the wall, ms: its two processors run far slower than the phone's here. */
const WALL_MS = 90 * 60_000;
/** By when the start-up assistant's first page stands, or the desk where that is behind the phone, ms after the first
 *  start, and how long a later start is given to the desk. */
const FIRST_START_MS = 100_000;
const LATER_START_MS = 100_000;
/** A page of the phone's has come when its picture stands still this long, a text cursor's blinking aside, and is waited
 *  for this long at most, ms of its time. */
const QUIET_MS = 2000;
const PAGE_MS = 20_000;
/** From the phone on its network to the cover's idle display, with the network's name and the clock, ms of its time. */
const COVER_MS = 15_000;
/** What the phone writes after a document was saved, ms of its time, before the phone is stopped. */
const WRITTEN_MS = 20_000;

/** A signal processor that stopped at an instruction the model does not have, in the phone's log. */
const FELL = /^dsp +(falls: |leaves out an instruction)/;

/** The computer's keys, by the phone's key each presses (the key map's lines under `[keys.keyboard]`). */
const ALT = { code: "AltLeft", key: "Alt", windowsVirtualKeyCode: 18, location: 1 };
const CTRL = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17, location: 1 };
const PC = {
  "kb-space": { code: "Space", key: " ", windowsVirtualKeyCode: 32 },
  "kb-menu": { code: "F10", key: "F10", windowsVirtualKeyCode: 121 },
  "kb-down": { code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 },
  "kb-right": { code: "ArrowRight", key: "ArrowRight", windowsVirtualKeyCode: 39 },
  "kb-documents": { code: "Digit6", key: "6", windowsVirtualKeyCode: 54, alt: true },
};
for (let n = 1; n <= 4; n++) PC[`cba${n}`] = { code: `F${n}`, key: `F${n}`, windowsVirtualKeyCode: 111 + n };
for (const c of "abcdefghijklmnopqrstuvwxyz") {
  PC[`kb-${c}`] = { code: `Key${c.toUpperCase()}`, key: c, windowsVirtualKeyCode: c.toUpperCase().charCodeAt(0) };
}
/** A computer's minus, and what types it on the phone. */
const MINUS = { code: "Minus", key: "-", windowsVirtualKeyCode: 189 };
const MINUS_KEYS = ["kb-6", "kb-lshift"];
for (const d of "0123456789") PC[`kb-${d}`] = { code: `Digit${d}`, key: d, windowsVirtualKeyCode: d.charCodeAt(0) };

/** The display a person sees, as the browser shows it, and as bright as it would be fully lit: the phone dims its light
 *  after a while without a key, and that is no other picture. */
async function display(p) {
  const clip = await p.eval(`(() => {
    const el = [...document.querySelectorAll("[data-phone-keys] :is([data-lcd], [data-sub-display])")]
      .find((e) => !e.closest("[inert]"));
    const b = el?.getBoundingClientRect();
    return b ? { x: b.left, y: b.top, width: b.width, height: b.height, scale: 1 } : null;
  })()`);
  if (clip === null) throw new Error("no display on the page");
  const { data } = await p.send("Page.captureScreenshot", { format: "png", clip });
  return lit(pngPixels(Buffer.from(data, "base64")));
}

/** A picture whose brightest colour is made white, the rest in proportion; one with nothing bright as it is. */
function lit({ w, h, px }) {
  let most = 0;
  for (let i = 0; i < 4 * w * h; i++) if (i % 4 !== 3 && px[i] > most) most = px[i];
  if (most < 32) return { w, h, px };
  return { w, h, px: px.map((v, i) => (i % 4 === 3 ? v : Math.round((v * 255) / most))) };
}

/** The part of two pictures of the main display that differs, 0 to 1, within `area` (its left, top, right and bottom,
 *  as parts of the display). */
function differs(a, b, [left, top, right, bottom] = [0, 0, 1, 1]) {
  if (a.w !== b.w || a.h !== b.h) return 1;
  let [off, all] = [0, 0];
  for (let y = Math.floor(a.h * top); y < Math.floor(a.h * bottom); y++) {
    for (let x = Math.floor(a.w * left); x < Math.floor(a.w * right); x++) {
      const i = 4 * (y * a.w + x);
      all++;
      if ([0, 1, 2].some((c) => Math.abs(a.px[i + c] - b.px[i + c]) > 48)) off++;
    }
  }
  return off / all;
}
/** The first line of a document's page (rows 32 to 55 of 200, columns 34 to 550 of 640). */
const FIRST_LINE = [0.053, 0.16, 0.86, 0.275];
/** A page's title (rows 6 to 30, columns 34 to 400). */
const PAGE_TITLE = [0.053, 0.03, 0.62, 0.15];
/** The pages this scene tells apart, each by the columns its title lies between: the start-up assistant's, and a new
 *  document's. */
const TITLES = {
  "Language selection": [112, 265],
  "Current city": [112, 206],
  "Time and date": [112, 224],
  Document: [41, 121],
};

/** The columns of the main display that hold something dark in a picture of it, between two of its columns and two of
 *  its rows. */
function inked({ w, h, px }, [left, right], [top, bottom]) {
  const [sx, sy] = [w / 640, h / 200];
  const ink = [];
  for (let x = Math.ceil(left * sx); x < right * sx; x++) {
    for (let y = Math.ceil(top * sy); y < bottom * sy; y++) {
      const i = 4 * (y * w + x);
      if (Math.max(px[i], px[i + 1], px[i + 2]) < 100) {
        ink.push(x / sx);
        break;
      }
    }
  }
  return ink;
}

/** Whether a picture shows the window that asks for the time and the date, by its title: a phone's first page where its
 *  first start was gone through as it was made. */
function asksTime(picture) {
  const ink = inked(picture, [210, 430], [40, 62]);
  return ink.length > 0 && Math.abs(ink[0] - 223) <= 2 && Math.abs(ink.at(-1) - 335) <= 2;
}

/** Whether a picture shows the window that says what has come ("You have:"), by those words: the operator's settings,
 *  which the network sends a new phone, while it is typed on or closed. */
function saysCome(picture) {
  const ink = picture.w > 2 * picture.h ? inked(picture, [182, 520], [34, 52]) : [];
  return ink.length > 0 && Math.abs(ink[0] - 184) <= 2 && Math.abs(ink.at(-1) - 254) <= 2;
}

/** The page of `TITLES` a picture of the main display shows; null for any other. */
function titled(picture) {
  const ink = inked(picture, [36, 400], [6, 26]);
  // what is left of a title is its page's own: the bar with the program's picture, or with the phone's signs alone
  const its = ([, [left, right]]) => {
    const own = ink.filter((x) => x >= left - 5);
    return own.length > 0 && Math.abs(own[0] - left) <= 2 && Math.abs(own.at(-1) - right) <= 2;
  };
  return Object.entries(TITLES).find(its)?.[0] ?? null;
}
/** How much of either may differ for one picture: the text cursor's own width is under this. */
const SAME = 0.02;
/** What a minute more on the phone's clock changes of a picture is under this. */
const CLOCK = 0.005;
/** What a text cursor that blinks changes of a picture is under this. */
const CURSOR = 0.0006;

/** Whether a picture shows anything: more than one colour. */
const drawn = ({ w, h, px }) => {
  for (let i = 4; i < 4 * w * h; i += 4) if ([0, 1, 2].some((c) => Math.abs(px[i + c] - px[c]) > 24)) return true;
  return false;
};

/** The picture of the display in sight once the phone has drawn there; null before. While the phone starts, the page has a
 *  line of its own over that display, which is no picture of the phone's. */
export async function pictured(p) {
  const starts = () => p.eval(`document.querySelector("[data-start-line]") !== null`);
  if (await starts()) return null;
  const now = await display(p);
  return drawn(now) && !(await starts()) ? now : null;
}

export async function communicatorScene({ page, die, at }, { shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const { b, p, errors } = await page({ dsp: null, at, extra: ["--window-size=1440,900"] });
  const seen = { steps: [], fell: [] };
  const guest = async () => (await state(p))?.phone.guest_ms ?? 0;
  /** The phone's key `name` pressed, held 120 ms of the phone's time and let go, then `after` ms of it; `mods`: held with
   *  it already. */
  const press = async (name, after = 400, mods = 0) => {
    const k = PC[name];
    await runFor(p, 0);
    if (k.alt) await key(p, ALT, true, 1);
    await key(p, k, true, k.alt ? 1 : mods);
    await untilMachine(p, (s) => (isDown(s, name) ? true : null), `${name} down in the phone`, { guest: 20_000 });
    await runFor(p, 120);
    await key(p, k, false, k.alt ? 1 : mods);
    if (k.alt) await key(p, ALT, false);
    await untilMachine(p, (s) => (isDown(s, name) ? null : true), `${name} up in the phone`, { guest: 20_000 });
    await runFor(p, after);
    await p.eval("window.__ngfxe.resume()");
  };
  /** The phone's key `name` pressed with its Ctrl, by the computer's: Ctrl goes down on the phone with the key. */
  const pressWithCtrl = async (name) => {
    await key(p, CTRL, true, 2);
    await press(name, 120, 2);
    await key(p, CTRL, false);
    const up = (s) => (isDown(s, "kb-ctrl") ? null : true);
    await untilMachine(p, up, "Ctrl up in the phone", { guest: 20_000 });
  };
  const typeMinus = async () => {
    const all = (down) => (s) => (MINUS_KEYS.every((name) => isDown(s, name) === down) ? true : null);
    await key(p, MINUS, true);
    await untilMachine(p, all(true), `${MINUS_KEYS.join(" and ")} down in the phone`, { guest: 20_000 });
    await runFor(p, 120);
    await key(p, MINUS, false);
    // Shift comes up a moment of the phone's time after the 6
    await p.eval("window.__ngfxe.resume()");
    await untilMachine(p, all(false), `${MINUS_KEYS.join(" and ")} up in the phone`, { guest: 20_000 });
    await runFor(p, 80);
    await p.eval("window.__ngfxe.resume()");
  };
  const type = async (text) => {
    for (const c of text) await (c === "-" ? typeMinus() : press(c === " " ? "kb-space" : `kb-${c}`, 80));
  };
  /** The machine run to `ms` of its own time. */
  const reach = (ms) =>
    untilMachine(p, (s) => (s?.phone.open && s.phone.guest_ms >= ms ? s : null), `${ms} ms of the phone's time`, {
      wall: WALL_MS,
    });
  const ran = async (ms) => reach((await guest()) + ms);
  /** When the phone was last started by a click, ms on the wall. */
  let clicked = 0;
  /** Where the running start is now: ms of the phone's time, and seconds on the wall since the click. */
  const reached = async () => ({ at_ms: await guest(), at_s: Math.round((Date.now() - clicked) / 100) / 10 });
  /** The machine run to `ms` of its own time, and where it was as its picture last changed by more than its clock. */
  const watched = async (ms) => {
    let [last, changed] = [await display(p), await reached()];
    for (let t = changed.at_ms; t < ms;) {
      await ran(Math.min(1000, ms - t));
      const [now, at] = [await display(p), await reached()];
      t = at.at_ms;
      if (differs(last, now) > CLOCK) [last, changed] = [now, at];
    }
    return changed;
  };
  /** The picture still for `QUIET_MS`, `PAGE_MS` waited at most. */
  const stood = async () => {
    const from = await guest();
    let [last, since] = [await display(p), from];
    for (;;) {
      await ran(500);
      const [now, t] = [await display(p), await guest()];
      if (differs(last, now) > CURSOR) [last, since] = [now, t];
      if (t - since >= QUIET_MS || t - from >= PAGE_MS) return now;
    }
  };
  /** The phone's next page, still (`stood`). The window that says what has come is closed, by its own key. */
  const settled = async () => {
    const now = await stood();
    if (!saysCome(now)) return now;
    await press("cba4");
    return stood();
  };
  /** The phone's answer to its key `name`, pressed `by`: a picture another than before, then still. */
  const turned = async (name, by = press) => {
    const before = await display(p);
    await by(name);
    const from = await guest();
    while (differs(before, await display(p)) < SAME) {
      if ((await guest()) - from > PAGE_MS) throw new Error(`${name} opened nothing`);
      await ran(500);
    }
    return settled();
  };
  /** The entry `down` steps under the first of the open File menu, and the first of the menu it opens. */
  const chosen = async (down) => {
    await turned("kb-menu");
    for (let i = 0; i < down; i++) await press("kb-down");
    await turned("kb-right");
    return turned("cba1");
  };
  /** The page `title` of `TITLES`, waited for and then still: between two of them the picture may stand still too. */
  const comes = async (title) => {
    const from = await guest();
    while (titled(await display(p)) !== title) {
      if ((await guest()) - from > PAGE_MS) throw new Error(`the page "${title}" has not come`);
      await ran(500);
    }
    await settled();
  };
  const step = async (name, f) => {
    if (seen.steps.some((s) => !s.ok)) return;
    const [t0, from] = [Date.now(), await guest()];
    const r = { name, ok: true };
    seen.steps.push(r);
    try {
      Object.assign(r, await f());
    } catch (e) {
      Object.assign(r, { ok: false, why: String(e?.message ?? e).slice(0, 4000) });
    }
    const ran_ms = (await guest().catch(() => 0)) - from;
    Object.assign(r, { wall_s: Math.round((Date.now() - t0) / 1000), ...(ran_ms > 0 ? { ran_ms } : {}) });
    if (!shots) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(
      join(shots, `${String(seen.steps.length).padStart(2, "0")}-${name}.png`),
      Buffer.from(data, "base64"),
    );
    writeFileSync(join(shots, "communicator.json"), JSON.stringify(seen, null, 2));
  };
  /** The running start's log, whole, kept with the pictures as `name`; what fell in it. */
  const logged = async (name) => {
    const text = await sessionLog(p, (await state(p)).phone.key);
    if (shots) writeFileSync(join(shots, `${name}.log`), text);
    seen.fell.push(...text.split(/\r?\n/).filter((l) => FELL.test(l)));
  };
  /** Close or Open on the page, until the phone is in the position `pose` and shows the display it has there. */
  const move = async (pose, main) => {
    await clickSettled(p, "[data-pose-switch]", "");
    await untilMachine(p, (s) => (s?.phone.pose === pose ? true : null), `the phone ${pose}`, { guest: 5000 });
    await until(
      () => p.eval(`!!document.querySelector("[data-phone-keys] [data-lcd]") === ${String(main)} || null`),
      10_000,
      `the display of the phone ${pose}`,
    );
  };
  let [image, written] = [null, null];
  try {
    await step("picked", async () => {
      await p.setFiles("ngfxe_open", [die, join(dirname(die), "final.nand")]);
      const listed = (s) => s.firmwareImages.find((i) => i.why === null);
      const s = await until(
        async () => {
          const s = await state(p);
          return s && !s.model.scanning && listed(s) ? s : null;
        },
        300_000,
        "the phone's image, both its files taken in",
      );
      image = listed(s);
      return { image: { model: image.model, product: image.product, key: image.key } };
    });
    await step("started", async () => {
      await toModel(p, image.product);
      clicked = Date.now();
      await pressWhere(
        p,
        "li[data-image] button[data-start-new]",
        `el.closest("li").dataset.image === ${JSON.stringify(image.key)}`,
        "the image's Start",
        { taken: await imageStartTaken(p, image.key), lateMs: 120_000 },
      );
      await newPhoneDialog(p, 120_000);
      // with its network, as a person makes it: a new phone takes the time from there, and asks for it without
      await create(p, NAME, { network: true, dsp: null });
      const s = await powerOn(p);
      if (s.phone.pose !== "closed") throw new Error(`a new phone starts ${String(s.phone.pose)}`);
    });
    await step("first-picture", async () => {
      await move("open", true);
      await untilMachine(p, () => pictured(p), "its first picture", {
        wall: WALL_MS,
        guest: FIRST_START_MS,
      });
      return await reached();
    });
    let city = false;
    await step("first-page", async () => {
      let first = null;
      while (first === null && (await guest()) < FIRST_START_MS) {
        await ran(1000);
        const now = await display(p);
        first = titled(now);
        if (asksTime(now)) throw new Error("a new phone asks for the time and the date");
      }
      const stands = await reached();
      await settled();
      city = first === "Current city";
      if (first === "Language selection") {
        await press("cba1");
        await comes("Current city");
        city = true;
      }
      if (city) await type("london");
      await settled();
      return { first, city, ...stands };
    });
    await step("assistant", async () => {
      // a phone made with its first start behind it has none
      if (!city) return;
      await press("cba1");
      await comes("Time and date");
      // the time and the date, "My contact card", its empty form, "Startup completed"
      for (let i = 0; i < 4; i++) {
        await press("cba1");
        await ran(8000);
        await settled();
      }
    });
    await step("documents", async () => {
      // the program draws its frame first, and may lose what is typed before its page
      await press("kb-documents");
      await comes("Document");
    });
    await step("typed", async () => {
      const before = await display(p);
      await type(LINE);
      written = await settled();
      const ink = differs(before, written, FIRST_LINE);
      if (ink < SAME) throw new Error(`the line typed changed ${ink} of the document's first line`);
      return { ink };
    });
    await step("name-asked", async () => {
      // "Save document"
      await turned("kb-s", pressWithCtrl);
      const saved = (await state(p))?.downloads ?? [];
      if (saved.length > 0) throw new Error(`Ctrl+S was the window's too: ${saved.map((d) => d.name).join(", ")}`);
      await type(TITLE);
      await settled();
    });
    await step("saved", async () => {
      const now = await turned("cba1");
      const [line, title] = [differs(written, now, FIRST_LINE), differs(written, now, PAGE_TITLE)];
      if (line > SAME || title === 0) throw new Error(`not the same line under a new title: ${line}, ${title}`);
      written = now;
    });
    await step("closed", async () => {
      await move("closed", false);
      await ran(3000);
    });
    await step("cover-on", async () => {
      // the phone on the cover has an on and off of its own, its power key, and the start has held it
      if (!(await state(p)).phone.telephone) throw new Error("its telephone is off");
      await untilMachine(p, () => pictured(p), "a picture on the cover", {
        wall: WALL_MS,
        guest: 60_000,
      });
      await settled();
    });
    await step("back-closed", async () => {
      // saved closed and started from its snapshot: the cover as it was, with no key and no turn of the lid, long before
      // the phone draws there again
      await untilMachine(p, (s) => s?.phone.net === "registered" || null, "the phone on its network", {
        wall: WALL_MS,
        guest: 60_000,
      });
      await ran(COVER_MS);
      const before = await settled();
      await logged("first-start");
      await stop(p, "Save snapshot and stop");
      await phoneMenu(p, NAME, "Snapshots");
      await clickSettled(p, "[data-snapshot] button", "Start from it");
      await untilMachine(
        p,
        (s) => (s?.phone.open && s.phone.state === "running") || null,
        "the phone from its snapshot",
      );
      if ((await state(p)).phone.pose !== "closed") throw new Error("a phone saved closed came back open");
      const now = await untilMachine(p, () => pictured(p), "the cover's picture from the snapshot", { guest: 3000 });
      const cover = differs(before, now);
      if (cover > SAME) throw new Error(`not the picture the cover had: ${cover} of it`);
      return { cover };
    });
    await step("opened", async () => {
      await move("open", true);
      const now = await settled();
      const line = differs(written, now, FIRST_LINE);
      if (line > SAME) throw new Error(`the document changed as the phone was closed: ${line} of its first line`);
    });
    await step("snapshot", async () => {
      const had = (await state(p)).downloads.length;
      await click(p, '[role="menuitem"]', "Emulator");
      await click(p, '[role="menuitem"]', "Save snapshot");
      const taken = await untilMachine(
        p,
        (s) => s?.downloads.slice(had).find((d) => d.name.endsWith(".snap")) ?? null,
        "the snapshot",
        { wall: WALL_MS },
      );
      // what is written after it is gone again as it is loaded
      await type(" again");
      const line = differs(written, await settled(), FIRST_LINE);
      if (line < SAME) throw new Error(`words typed after the snapshot changed ${line} of the document's first line`);
      return { snapshot: taken.name };
    });
    await step("loaded", async () => {
      await click(p, '[role="menuitem"]', "Emulator");
      await click(p, '[role="menuitem"]', "Load the last snapshot");
      await untilMachine(p, (s) => s?.log.some((l) => l.includes("restored")) || null, "the snapshot loaded");
      const line = differs(written, await settled(), FIRST_LINE);
      if (line > SAME) throw new Error(`not the document of the snapshot: ${line} of its first line`);
    });
    await step("left", async () => {
      // the program writes its list of recent documents as it is left
      await turned("cba4");
    });
    await step("stopped", async () => {
      await ran(WRITTEN_MS);
      await logged("from-snapshot");
      await stop(p, "Stop now");
    });
    await step("started-again", async () => {
      clicked = Date.now();
      await powerOn(p, 1, NAME);
      await move("open", true);
      const stands = await watched(LATER_START_MS);
      const now = await settled();
      if (asksTime(now)) throw new Error("a phone whose clock was kept asks for the time and the date");
      return stands;
    });
    await step(LAST, async () => {
      await press("kb-documents");
      await comes("Document");
      // "Recent documents", its first
      const now = await chosen(2);
      const [line, title] = [differs(written, now, FIRST_LINE), differs(written, now, PAGE_TITLE)];
      if (line > SAME || title > SAME) throw new Error(`not the document that was saved: ${line}, ${title}`);
    });
  } finally {
    const open = await state(p).then(
      (s) => s?.phone.open === true,
      () => false,
    );
    if (open) await logged("last-start").catch((e) => errors.push(String(e)));
    seen.errors = errors.slice(-10);
    seen.notices = await state(p)
      .then((s) => s.diag.notices.slice(-10).map((n) => n.text))
      .catch(() => null);
    if (shots) writeFileSync(join(shots, "communicator.json"), JSON.stringify(seen, null, 2));
    await b.close();
  }
  const through = seen.steps.at(-1)?.name === LAST && seen.steps.every((s) => s.ok);
  return { ok: through && errors.length === 0 && seen.fell.length === 0, seen };
}
