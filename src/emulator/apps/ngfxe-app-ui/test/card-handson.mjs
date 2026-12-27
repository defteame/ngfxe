// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `card-handson` scene (on a page that offers the models still being brought up: the local env.json's
// `models.early`): a person's tasks with a 6230's memory card in the browser app on the real core, in a desktop's window
// (`DESK`: the menu beside the phone), a shot of the page after each (`--shots DIR`, PNGs, and `handson.json`: what each
// step saw): the 6230's die (`--die`) taken in on its page; a new phone instance of it, its Memory card row (an empty
// card of 32 MB by default), started; its Configuration's row and *All files* with the card; an MP3 (`--card-mp3`) put on
// the running phone's card (asked, the phone off and on again; what the page said meanwhile kept as a timeline), then
// played by the phone's music player (Menu › Media › Music player, then Play: the track heard, the player's screen
// moving; the MP3 has to sound from its start, which is looked at first: a silent one says nothing about the phone); the file in *All files* and in its kind; at a phone's width under a finger, a note put on the card beside it
// (meanwhile nothing in the list chosen, saved or added), the toast that says so as the menu's sheet closes, the hit
// areas of the card's controls, and a film more than the card holds (its refusal, a toast that stays, as the sheet
// opens and closes, dismissed with the sheet open); both files deleted over the cable, the card's room given back once
// the phone has written its table; the phone instance exported with its card from its Actions (the zip kept beside the
// shots), then imported in a fresh browser, its card there. Each step goes on from where the last left the page; one
// that fails is shot and said, and the scene fails. The page's sound is tapped (e2e.mjs's `SOUND_TAP` and `heard`, in
// `h`).

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  create,
  imageStartTaken,
  menuAway,
  menuSection,
  newPhoneDialog,
  phoneMenu,
  phoneRow,
  pressPhone,
  pressTaken,
  pressWhere,
  reveal,
  screen,
  state,
  toModel,
  untilMachine,
} from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

/** A desktop's window: the menu stands beside the phone. */
const DESK = "--window-size=1280,860";
/** How long the 6230 runs to its idle screen, ms of its own time, after a start (its operator network off). */
const TO_IDLE_MS = 45_000;
/** The longest a step that waits for the machine waits on the wall, ms (the 6230's own DSP code in a browser). */
const WALL_MS = 30 * 60_000;
/** The keys from the idle screen to the Music player's track list: one that wakes the screen, Menu, Media, then down
 *  the list to the Music player and Select. */
const WALK = ["end", "select", "6", "down", "down", "select"];
/** The sound tap's windows of 100 ms the track must be heard in: a second of it. */
const HEARD_WINDOWS = 10;
/** An MP3's windows of 100 ms looked at for a sound of its own before it is played: its first three seconds. */
const SOUNDING_WINDOWS = 30;
/** The scene's steps: all of them passed is the scene passed. */
const STEPS = 13;
/** A phone's window, as the shot matrix's (CSS pixels), under a finger. */
const PHONE_WINDOW = { width: 390, height: 844, deviceScaleFactor: 2, mobile: true };
/** The note put on the card beside the MP3, and the film more than a card of 32 MB holds (made beside the shots). */
const NOTE = "Note.txt";
const FILM = "Film.3gp";
const FILM_BYTES = 40_000_000;
/** What the page lets a person do while the card is changed, looked at on every frame it says so (a page expression
 *  that starts the watch, `window.__held`): the rows listed at most, and each control of the list found enabled then
 *  (a row's box, its save, its delete, Select all, Save all, Add files…). */
const WATCH_HELD = `(() => {
  const seen = { frames: 0, rows: 0, open: [] };
  window.__held = seen;
  const on = (sel) => [...document.querySelectorAll(sel)].filter((e) => e.disabled !== true && e.getAttribute("aria-disabled") !== "true");
  const NAMED = [
    ['li[data-file] [data-slot="checkbox"]', "a row's box"],
    ["li[data-file] [data-save-file]", "a row's save"],
    ["li[data-file] [data-delete-file]", "a row's delete"],
    ['[aria-label="Select all"]', "Select all"],
    ["[data-save-all], [data-save-chosen]", "Save all"],
    ["[data-add-files]", "Add files…"],
  ];
  const look = () => {
    if (window.__held !== seen) return;
    if (document.querySelector("[data-card-doing]")) {
      seen.frames += 1;
      seen.rows = Math.max(seen.rows, document.querySelectorAll("li[data-file]").length);
      for (const [sel, name] of NAMED) if (on(sel).length > 0 && !seen.open.includes(name)) seen.open.push(name);
    }
    requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
  return true;
})()`;
/** Where the front toast stands, its kind and its words; the menu's sheet and the phone's bar (window pixels). */
const TOAST_AT = `JSON.stringify((() => {
  const box = (e) => {
    const r = e?.getBoundingClientRect();
    return r && r.width > 0 && r.height > 0
      ? { top: Math.round(r.top), bottom: Math.round(r.bottom), left: Math.round(r.left), right: Math.round(r.right) }
      : null;
  };
  const t = document.querySelector('[data-sonner-toast][data-front="true"]:not([data-toast-measure])');
  return {
    toast: box(t),
    type: t?.getAttribute("data-type") ?? null,
    words: t?.querySelector("[data-title]")?.textContent ?? null,
    sheet: box(document.querySelector('[data-menu="sheet"]')),
    bar: box(document.querySelector("[data-status-line]")),
  };
})())`;
/** The box a press reaches of the element `sel` (its own and its hit band's, its positioned pseudo-elements), CSS
 *  pixels wide and high, as the shot matrix's target check counts it; null: not shown. */
const hitArea = (sel) => `JSON.stringify((() => {
  const el = document.querySelector(${JSON.stringify(sel)});
  if (!el) return null;
  const px = (v) => parseFloat(v) || 0;
  const r = el.getBoundingClientRect();
  const box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
  const s = getComputedStyle(el);
  const p = {
    left: r.left + px(s.borderLeftWidth),
    top: r.top + px(s.borderTopWidth),
    right: r.right - px(s.borderRightWidth),
    bottom: r.bottom - px(s.borderBottomWidth),
  };
  for (const k of ["::before", "::after"]) {
    const q = getComputedStyle(el, k);
    if (q.content === "none" || q.position !== "absolute") continue;
    const w = px(q.width) + px(q.paddingLeft) + px(q.paddingRight) + px(q.borderLeftWidth) + px(q.borderRightWidth);
    const h = px(q.height) + px(q.paddingTop) + px(q.paddingBottom) + px(q.borderTopWidth) + px(q.borderBottomWidth);
    const left = q.left !== "auto" ? p.left + px(q.left) : p.right - px(q.right) - w;
    const top = q.top !== "auto" ? p.top + px(q.top) : p.bottom - px(q.bottom) - h;
    box.left = Math.min(box.left, left);
    box.top = Math.min(box.top, top);
    box.right = Math.max(box.right, left + w);
    box.bottom = Math.max(box.bottom, top + h);
  }
  return { w: Math.round(box.right - box.left), h: Math.round(box.bottom - box.top) };
})())`;
/** What the page says of the running phone and its card, a page expression (JSON): the badge, what goes on the card,
 *  the phone's state and session, the files listed. */
const PAGE_NOW = `JSON.stringify([
  document.querySelector("[data-phone-state]")?.textContent ?? null,
  document.querySelector("[data-card-doing]")?.textContent ?? null,
  window.__ngfxe.state().phone?.state ?? null,
  window.__ngfxe.state().phone?.session ?? null,
  [...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label")).join(","),
])`;

/** How many of an MP3's first `SOUNDING_WINDOWS` windows sound, by the browser's own decoder: over −40 dBFS, as the
 *  sound tap counts what it hears. */
async function sounding(p, mp3) {
  // enough of it at 320 kbit/s
  const head = readFileSync(mp3).subarray(0, 200_000).toString("base64");
  return p.eval(`(async () => {
    const bytes = Uint8Array.from(atob("${head}"), (c) => c.charCodeAt(0));
    const sound = await new OfflineAudioContext(1, 1, 44100).decodeAudioData(bytes.buffer);
    const samples = sound.getChannelData(0);
    const n = Math.round(sound.sampleRate / 10);
    let loud = 0;
    for (let w = 0; w < ${SOUNDING_WINDOWS}; w++) {
      const part = samples.subarray(w * n, (w + 1) * n);
      if (Math.sqrt(part.reduce((sum, x) => sum + x * x, 0) / n) > 0.01) loud++;
    }
    return loud;
  })()`);
}

export async function cardHandsOn(h, { shots, mp3 }) {
  const desk = { dsp: null, extra: [DESK], preload: h.SOUND_TAP };
  const { b, p, errors } = await h.page(desk);
  const dl = await h.downloads(b);
  const seen = { steps: [] };
  let n = 0;
  /** The page `at` (the scene's own by default) as it is now, `name`d, numbered in order. */
  const shot = async (name, at = p) => {
    const { data } = await at.send("Page.captureScreenshot", { format: "png" });
    n += 1;
    const file = `${String(n).padStart(2, "0")}-${name}.png`;
    writeFileSync(join(shots, file), Buffer.from(data, "base64"));
    return file;
  };
  /** The page a failing step is shot on: the scene's, the fresh browser's in the last step. */
  let shown = p;
  /** A step: what it saw, or why it failed (shot as it failed). */
  const step = async (name, f) => {
    const t = Date.now();
    try {
      const r = (await f()) ?? {};
      seen.steps.push({ name, ok: true, s: Math.round((Date.now() - t) / 1000), ...r });
      return true;
    } catch (e) {
      const why = String(e?.message ?? e).slice(0, 600);
      const file = await shot(`${name}-failed`, shown).catch(() => null);
      seen.steps.push({ name, ok: false, s: Math.round((Date.now() - t) / 1000), why, shot: file });
      return false;
    }
  };
  /** The machine run `ms` of its own time from now. */
  const ran = async (ms) => {
    const from = (await state(p)).phone.guest_ms;
    await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.guest_ms >= from + ms ? s : null),
      `${ms} ms of the phone's time`,
      { wall: WALL_MS },
    );
  };
  /** The phone's screen saved beside the shots, numbered as the last shot. */
  const lcd = async (name) => {
    writeFileSync(
      join(shots, `${String(n).padStart(2, "0")}-${name}-screen.png`),
      Buffer.from(await screen(p), "base64"),
    );
  };
  /** The keyboard given to the phone, as a click on its stage gives it: a key pressed on a control works the control. */
  const keysToPhone = () =>
    p.eval(`document.querySelector("[data-phone-keys]")?.focus({ preventScroll: true }) ?? null`);
  /** The overlay `sel` on the page `at` closed by Escape, and gone. */
  const escape = async (at, sel) => {
    for (const type of ["keyDown", "keyUp"])
      await at.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await until(() => at.eval(`!document.querySelector(${JSON.stringify(sel)}) || null`), 5000, `${sel} closed`);
  };
  /** Phone content's listing read on the page `at` (its state `ready`) within `ms`; else fails saying where it stood. */
  const filesRead = async (ms, at = p) => {
    const now = () => at.eval(`document.querySelector("[data-files-read]")?.dataset.filesRead ?? "not shown"`);
    await until(async () => ((await now()) === "ready" ? true : null), ms, "the phone's files read").catch(
      async (e) => {
        const why = await at.eval(`document.querySelector("[data-files-failed]")?.textContent ?? null`);
        throw new Error(`${String(e?.message ?? e)}: it stood at ${await now()}${why === null ? "" : ` (${why})`}`);
      },
    );
  };
  /** A folder of All files opened by its name. */
  const folder = async (name, at = p) => {
    await clickSettled(at, `li[data-folder=${JSON.stringify(name)}] [data-row]`, "");
    await filesRead(30000, at);
    await sleep(500);
  };
  /** The running phone's Phone content at its kinds, backed up to from a folder or a kind shown, its files read. */
  const toKinds = async () => {
    await menuSection(p, "files");
    for (
      let i = 0;
      i < 4 &&
      (await p.eval(
        `!document.querySelector('[data-files="kinds"]') && !!document.querySelector("[data-files-back]")`,
      ));
      i++
    ) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(400);
    }
    await filesRead(180000);
  };
  /** A kind of Phone content (`all`: All files) opened from its kinds. */
  const kind = async (id, at = p) => {
    await clickSettled(at, `[data-files-kind=${JSON.stringify(id)}]`, "");
    await sleep(500);
  };
  /** The MP3 among the files listed on the page `at`: its row's name, or null. */
  const mp3Row = (at = p) =>
    at.eval(
      `[...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label")).find((x) => /\\.mp3$/i.test(x)) ?? null`,
    );
  /** All files' row of the card on the page `at`: its words (its files, how full it is), or null. */
  const cardRow = (at = p) => at.eval(`document.querySelector('li[data-folder="Memory card"]')?.textContent ?? null`);
  /** The names of the files listed. */
  const rows = () => p.eval(`[...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label"))`);
  /** The page at a phone's width under a finger (`on`), else back in the scene's desktop window, laid out again. */
  const phoneWindow = async (on) => {
    if (on) {
      await p.send("Emulation.setDeviceMetricsOverride", PHONE_WINDOW);
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    } else {
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: false });
      await p.send("Emulation.clearDeviceMetricsOverride");
    }
    await until(
      () => p.eval(`matchMedia("(any-pointer: coarse)").matches === ${String(on)} || null`),
      5000,
      on ? "a finger's window" : "the desktop's window",
    );
    await sleep(1000);
  };
  /** Files put on the card from its folder shown (asked, answered): what the page let a person do while it changed
   *  (`WATCH_HELD`), once it has; `refused`: the change said no, a toast saying so. */
  const putOnCard = async (file, name) => {
    await p.setFiles("ngfxe_add", [file]);
    await until(() => p.eval(`!!document.querySelector("[data-card-add-ask]") || null`), 10000, "the question");
    await sleep(300);
    await p.eval(WATCH_HELD);
    await clickSettled(p, "[data-card-add-go]", "");
    await until(
      () => p.eval(`!!document.querySelector("[data-card-doing]") || null`),
      30000,
      "what goes on the card, said",
    );
    await shot(`${name}-while-off`);
    await until(() => p.eval(`!document.querySelector("[data-card-doing]") || null`), 600000, "the card changed");
    const held = JSON.parse(await p.eval(`JSON.stringify(window.__held ?? null)`));
    await p.eval(`(window.__held = null)`);
    return held;
  };
  /** The front toast, its kind and words, the sheet and the bar, as they stand now. */
  const toastAt = async () => JSON.parse(await p.eval(TOAST_AT));
  /** The box `a` and `b` share, in pixels high (0: none). */
  const over = (a, b) =>
    a === null || b === null || a.right <= b.left || b.right <= a.left
      ? 0
      : Math.max(0, Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top));
  let image = null;
  let phone = null;
  let exported = null;
  let other = null;
  // the note and the film, made beside the shots for the steps at a phone's width (the film taken away after)
  const note = join(shots, NOTE);
  const film = join(shots, FILM);
  writeFileSync(note, "A note for the memory card.\n");
  try {
    await step("die-taken-in", async () => {
      // on the 6230's own page (its family's module, the models still being brought up offered), as a person takes in
      // a flash image of it
      await toModel(p, "RH-12");
      const before = (await state(p)).firmwareImages.map((i) => i.key);
      await p.setFiles("ngfxe_open", [h.die]);
      const s = await until(
        async () => {
          const s = await state(p);
          return s && !s.model.scanning && s.firmwareImages.some((i) => i.why === null && !before.includes(i.key))
            ? s
            : null;
        },
        300000,
        "the 6230's image among the firmware images",
      );
      image = s.firmwareImages.find((i) => i.why === null && !before.includes(i.key));
      await shot("die-taken-in");
      return { image: image.key, product: image.product };
    });
    // a new phone instance: its Memory card row, an empty card of 32 MB by default; Start
    await step("new-phone", async () => {
      await toModel(p, image.product);
      await pressWhere(
        p,
        "li[data-image] button[data-start-new]",
        `el.closest("li").dataset.image === ${JSON.stringify(image.key)}`,
        "the image's Start",
        {
          taken: await imageStartTaken(p, image.key),
          lateMs: 120000,
        },
      );
      await newPhoneDialog(p, 120000);
      await reveal(p, "[data-new-phone] [data-card-row]");
      await p.eval(
        `document.querySelector("[data-new-phone] [data-card-row]")?.scrollIntoView({ block: "center" }) ?? null`,
      );
      await sleep(400);
      const card = await p.eval(`document.querySelector("[data-new-phone] [data-card-row]")?.dataset.cardRow ?? null`);
      await shot("new-phone-card-row");
      phone = await create(p, "My 6230", { dsp: null });
      return { card, phone: phone?.name ?? null };
    });
    await step("running", async () => {
      await ran(TO_IDLE_MS);
      await shot("running");
      await lcd("idle");
    });
    // its card: the Configuration's row, All files
    await step("config-row", async () => {
      await menuSection(p, "config");
      await reveal(p, '[data-section-body="config"] [data-card-row]');
      await p.eval(
        `document.querySelector('[data-section-body="config"] [data-card-row]')?.scrollIntoView({ block: "center" }) ?? null`,
      );
      await sleep(400);
      const row = await p.eval(
        `document.querySelector('[data-section-body="config"] [data-card-row]')?.textContent ?? null`,
      );
      await shot("config-card-row");
      return { row };
    });
    await step("all-files", async () => {
      await toKinds();
      await kind("all");
      const card = await until(() => cardRow(), 30000, "the card's folder");
      await shot("all-files");
      await folder("Memory card");
      const inside = await p.eval(
        `[...document.querySelectorAll("li[data-folder], li[data-file]")].map((l) => l.dataset.folder ?? l.getAttribute("aria-label"))`,
      );
      await shot("card-folder");
      return { card, inside };
    });
    // an MP3 on the running phone's card, where All files shows it: asked, the phone off and on again
    await step("add-mp3", async () => {
      await p.setFiles("ngfxe_add", [mp3]);
      await until(() => p.eval(`!!document.querySelector("[data-card-add-ask]") || null`), 10000, "the question");
      await sleep(300);
      await shot("add-asked");
      // what the page says from the answer on, each change of it with its time (ms after the answer): the badge, what
      // goes on, the phone's state and session, the files listed
      const timeline = [];
      const t0 = Date.now();
      let watching = true;
      const watched = (async () => {
        let last = "";
        while (watching) {
          const now = await p.eval(PAGE_NOW).catch(() => null);
          if (now !== null && now !== last) {
            timeline.push([Date.now() - t0, ...JSON.parse(now)]);
            last = now;
          }
          await sleep(100);
        }
      })();
      try {
        await clickSettled(p, "[data-card-add-go]", "");
        await until(
          () => p.eval(`!!document.querySelector("[data-card-doing]") || null`),
          30000,
          "what goes on the card, said",
        );
        const doing = await p.eval(`document.querySelector("[data-card-doing]")?.textContent ?? null`);
        const badge = await p.eval(`document.querySelector("[data-phone-state]")?.dataset.phoneState ?? null`);
        // the question gone as it fades (a shot in its fading would show it still asking)
        await until(() => p.eval(`!document.querySelector("[data-card-add-ask]") || null`), 5000, "the question gone");
        await shot("add-while-off");
        await until(() => p.eval(`!document.querySelector("[data-card-doing]") || null`), 600000, "the card changed");
        const told = await p.eval(
          `[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent.trim()).join(" | ")`,
        );
        const listed = await until(() => mp3Row(), 300000, "the MP3 listed");
        watching = false;
        await watched;
        await ran(TO_IDLE_MS);
        await shot("add-done");
        return { doing, badge, told, listed, timeline };
      } finally {
        watching = false;
      }
    });
    // played by the phone's music player: Menu › Media › Music player (its track list), then Play
    await step("played", async () => {
      const own = await sounding(p, mp3);
      if (own < 2 * HEARD_WINDOWS) {
        throw new Error(`--card-mp3 is silent at its start: ${own} of its first ${SOUNDING_WINDOWS} windows sound`);
      }
      await keysToPhone();
      // a key that only wakes the screen where its saver shows first (the first key there does nothing else), then
      // the menu, Media and down its list to the Music player, as a person scrolls to it; the screen after each key
      // kept beside the shots
      for (const [i, k] of WALK.entries()) {
        await pressPhone(p, k);
        await ran(1500);
        writeFileSync(
          join(shots, `${String(n).padStart(2, "0")}-key${String(i + 1)}-${k}-screen.png`),
          Buffer.from(await screen(p), "base64"),
        );
      }
      await ran(3000);
      await shot("music-player");
      await lcd("music-player");
      const from = await p.eval("performance.now()");
      await pressPhone(p, "select");
      await ran(1500);
      const a = await screen(p);
      await ran(1500);
      const z = await screen(p);
      await shot("playing");
      await lcd("playing");
      const sound = await h.heard(p, from);
      const said = {
        loud: sound.loud,
        windows: sound.windows,
        rms_max: Number(sound.rms_max.toFixed(3)),
        screen_moving: a !== z,
        clock: sound.clock,
      };
      if (sound.loud < HEARD_WINDOWS) throw new Error(`the track not heard: ${JSON.stringify(said)}`);
      // its end, then the idle screen
      await ran(5000);
      await pressPhone(p, "end");
      await ran(1500);
      return said;
    });
    // the file in All files (in the card's folder) and in its kind
    await step("found", async () => {
      await toKinds();
      await kind("all");
      await until(() => cardRow(), 30000, "the card's folder");
      const card = await cardRow();
      await folder("Memory card");
      const inAll = await until(() => mp3Row(), 30000, "the MP3 in the card's folder");
      await shot("found-in-all-files");
      await toKinds();
      await kind("music");
      const inMusic = await until(() => mp3Row(), 30000, "the MP3 among the music");
      await shot("found-in-music");
      return { card, inAll, inMusic };
    });
    // at a phone's width under a finger: a note put on the card beside the MP3, from its folder in the menu's sheet,
    // nothing in the list chosen, saved or added meanwhile; the toast saying it is on, where it stands with the sheet
    // open and once the sheet is closed
    await step("note-added", async () => {
      await phoneWindow(true);
      await toKinds();
      await kind("all");
      await folder("Memory card");
      await until(() => mp3Row(), 30000, "the MP3 in the card's folder");
      const held = await putOnCard(note, "note");
      const open = await until(
        async () => {
          const t = await toastAt();
          return t.toast !== null ? t : null;
        },
        10000,
        "the toast saying it is on",
      );
      await shot("note-told-sheet-open");
      await menuAway(p);
      await sleep(600);
      const closed = await toastAt();
      await shot("note-told-sheet-closed");
      await menuSection(p, "files");
      await toKinds();
      await kind("all");
      await folder("Memory card");
      const listed = await until(async () => ((await rows()).includes(NOTE) ? NOTE : null), 300000, "the note listed");
      await ran(TO_IDLE_MS);
      if (held === null || held.frames === 0) throw new Error("the card's change was not seen under way");
      if (held.open.length > 0) throw new Error(`while the card changed, enabled: ${held.open.join(", ")}`);
      if (held.rows === 0) throw new Error("no rows listed while the card changed");
      if (over(open.toast, open.sheet) > 0) throw new Error(`the toast over the sheet: ${JSON.stringify(open)}`);
      return { held, listed, toast: { open, closed } };
    });
    // at a phone's width under a finger: the hit areas of the card's controls (Change… in the configuration, Save card
    // image and Take out in its dialog, Add files… in its folder); a film more than the card holds, refused: the toast
    // saying so stays until it is closed, where it stands with the sheet open, closed and open again (never over the
    // sheet nor over the phone's bar), and its ×, 44 px under a finger, pressed with the sheet open, takes it at once
    // and leaves the sheet open. The steps after it go on in the desktop's window, however it ends
    const filmRefused = async () => {
      await phoneWindow(true);
      const hits = {};
      await menuSection(p, "config");
      const sim = '[data-section-body="config"] [data-config-section="sim"]';
      if (!(await p.eval(`!!document.querySelector(${JSON.stringify(`${sim}[data-open]`)})`)))
        await clickSettled(p, `${sim} h3 button`, "");
      await p.eval(
        `document.querySelector(${JSON.stringify(`${sim} [data-card-row]`)})?.scrollIntoView({ block: "center" }) ?? null`,
      );
      await sleep(400);
      hits.change = JSON.parse(await p.eval(hitArea(`${sim} [data-card-row] button`)));
      await clickSettled(p, `${sim} [data-card-row] button`, "Change");
      await until(
        () => p.eval(`!!document.querySelector("[data-memory-card]") || null`),
        10000,
        "Memory card's dialog",
      );
      await sleep(400);
      hits.save = JSON.parse(await p.eval(hitArea("[data-card-save]")));
      hits.out = JSON.parse(await p.eval(hitArea("[data-card-out]")));
      await shot("card-dialog-finger");
      await escape(p, "[data-memory-card]");
      await menuSection(p, "files");
      await toKinds();
      await kind("all");
      await folder("Memory card");
      hits.add = JSON.parse(await p.eval(hitArea("[data-add-files]")));
      writeFileSync(film, Buffer.alloc(FILM_BYTES));
      await putOnCard(film, "film");
      const open = await until(
        async () => {
          const t = await toastAt();
          return t.type === "error" ? t : null;
        },
        300000,
        "the card's refusal, said",
      );
      await shot("refused-sheet-open");
      await menuAway(p);
      await sleep(600);
      const closed = await toastAt();
      await shot("refused-sheet-closed");
      await menuSection(p, "files");
      await sleep(600);
      const again = await toastAt();
      await shot("refused-sheet-again");
      const close = '[data-sonner-toast][data-type="error"] [data-close-button]';
      hits.close = JSON.parse(await p.eval(hitArea(close)));
      await clickSettled(p, close, "");
      await until(
        () => p.eval(`!document.querySelector('[data-sonner-toast][data-type="error"]') || null`),
        5000,
        "the refusal closed",
      );
      const sheetKept = await p.eval(`!!document.querySelector('[data-menu="sheet"]')`);
      await shot("refused-closed");
      if (!sheetKept) throw new Error("the sheet closed as the toast's × was pressed");
      const small = Object.entries(hits).filter(([, b]) => b === null || b.w < 44 || b.h < 44);
      if (small.length > 0) throw new Error(`hit areas under 44 px: ${JSON.stringify(Object.fromEntries(small))}`);
      const wrong = [
        ...(closed.type === "error" && again.type === "error" ? [] : ["it did not stay"]),
        ...(over(open.toast, open.sheet) > 0 ? ["over the open sheet"] : []),
        ...(over(again.toast, again.sheet) > 0 ? ["over the sheet open again"] : []),
        ...(over(closed.toast, closed.bar) > 0 ? ["over the phone's bar"] : []),
      ];
      if (wrong.length > 0)
        throw new Error(`the refusal's toast ${wrong.join(", ")}: ${JSON.stringify({ open, closed, again })}`);
      return { hits, toast: { open, closed, again }, sheetKept };
    };
    await step("film-refused", async () => {
      try {
        return await filmRefused();
      } finally {
        await phoneWindow(false).catch(() => null);
        // the phone back at its idle screen after its start
        await ran(TO_IDLE_MS).catch(() => null);
      }
    });
    // deleted over the cable, from the card's folder: both files chosen with Select all
    await step("deleted", async () => {
      await toKinds();
      await kind("all");
      await folder("Memory card");
      const row = await until(() => mp3Row(), 30000, "the MP3 in the card's folder");
      const chosen = await rows();
      await clickSettled(p, '[aria-label="Select all"]', "");
      await clickSettled(p, "[data-delete-chosen]", "");
      await until(
        () => p.eval(`!!document.querySelector("[data-delete-ask]") || null`),
        10000,
        "the delete's question",
      );
      // in place, as it comes in with its own motion
      await sleep(400);
      const asked = await p.eval(`document.querySelector("[data-delete-ask]")?.textContent ?? null`);
      await shot("delete-asked");
      await clickSettled(p, "[data-delete-ask] button", "Delete");
      await until(() => p.eval(`!document.querySelector("li[data-file]") || null`), 300000, "the files gone");
      await shot("deleted");
      await toKinds();
      await kind("all");
      const first = await until(() => cardRow(), 30000, "the card's folder");
      // the card's room given back once the phone has written its table too (a delete answers before that): the row
      // as it first said, and how long the phone took to say none of it is used, of its own time
      const from = (await state(p)).phone.guest_ms;
      const card = await untilMachine(
        p,
        async (s) => {
          const r = await cardRow();
          return (r !== null && / 0 KB of /.test(r)) || (s?.phone.guest_ms ?? 0) > from + 60_000 ? r : null;
        },
        "the card's room given back",
        { wall: WALL_MS },
      );
      const after_ms = (await state(p)).phone.guest_ms - from;
      await shot("card-after-delete");
      if (!/ 0 KB of /.test(card ?? "")) throw new Error(`a minute on, the card still says ${JSON.stringify(card)}`);
      return { row, chosen, asked, first, card, after_ms };
    });
    // the phone instance exported, running, from its Actions: its card in the zip
    await step("exported", async () => {
      await menuSection(p, "actions");
      await clickSettled(p, '[data-section-body="actions"] button', "Export phone instance");
      await until(
        () => p.eval(`!!document.querySelector("[data-export-instance]") || null`),
        10000,
        "Export phone instance's dialog",
      );
      await sleep(300);
      await shot("export-asked");
      const handed = JSON.stringify((await state(p)).downloads);
      await pressTaken(p, "[data-export-instance-run]", "", {
        what: "Export phone instance's Export",
        taken: (s) => JSON.stringify(s?.downloads) !== handed || null,
        refusal: true,
      });
      const zip = await dl.wait(".zip", 600000);
      const entries = zipEntries(readFileSync(zip));
      const card = entries.find((e) => e.name.endsWith("/media/upp.mmc"));
      exported = join(shots, "exported.zip");
      writeFileSync(exported, readFileSync(zip));
      if (!card) throw new Error(`no card in the zip: ${entries.map((e) => e.name).join(", ")}`);
      await shot("exported");
      return { entries: entries.map((e) => e.name), card: card.data.length };
    });
    // imported in a fresh browser (nothing of the first): the phone and its card
    await step("imported", async () => {
      if (exported === null) throw new Error("no zip to import: the export gave none");
      other = await h.page(desk);
      shown = other.p;
      const at = other.p;
      await at.setFiles("ngfxe_instance", [exported]);
      const ph = await until(
        async () => {
          const x = await state(at);
          return x && !x.model.scanning ? (x.phones[0] ?? null) : null;
        },
        120000,
        "the phone taken in",
      );
      // Home laid out still after the import (its row where a press finds it a second later, its toasts gone): a menu
      // opened while the page still moves follows its button, and a press at an item's old place takes another
      let was = "";
      await until(
        async () => {
          const now = await at.eval(`JSON.stringify([
            document.querySelector(${JSON.stringify(phoneRow(ph.name))})?.getBoundingClientRect().toJSON() ?? null,
            document.querySelectorAll("[data-sonner-toast]").length,
            document.documentElement.scrollHeight,
          ])`);
          const still = now === was && !now.startsWith("[null");
          was = now;
          await sleep(1000);
          return still || null;
        },
        60000,
        "Home still after the import",
      );
      await phoneMenu(at, ph.name, "Memory card…", { done: `!!document.querySelector("[data-memory-card]")` });
      await sleep(400);
      const card = await at.eval(`document.querySelector("[data-card-in]")?.textContent ?? null`);
      await shot("imported-card", at);
      await escape(at, "[data-memory-card]");
      await phoneMenu(at, ph.name, "Phone content…", { done: `!!document.querySelector("[data-files-dialog]")` });
      await filesRead(180000, at);
      await kind("all", at);
      const row = await until(() => cardRow(at), 30000, "the card's folder");
      await shot("imported-all-files", at);
      return { phone: ph.name, card, row };
    });
  } finally {
    seen.errors = errors.slice(-10);
    if (other !== null) {
      seen.importErrors = other.errors.slice(-10);
      await other.b.close();
    }
    writeFileSync(join(shots, "handson.json"), JSON.stringify(seen, null, 2));
    rmSync(film, { force: true });
    dl.remove();
    await b.close();
  }
  return { ok: seen.steps.every((s) => s.ok) && seen.steps.length === STEPS, seen };
}
