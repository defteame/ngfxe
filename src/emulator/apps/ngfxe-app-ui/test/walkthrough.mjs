// SPDX-License-Identifier: MPL-2.0
// Walkthrough screenshots: the app as a person meets it on the web (the local stack, deploy/local, serving the app and
// its registry's flash images), driven in a fresh Chrome profile, a PNG at each step, in the dark and light themes, on
// a desktop's window and a phone's. Nothing is asserted beyond reaching each step; a step that cannot be reached (no
// image to download, no package for a build) is skipped and reported. The screenshots show the emulated firmware's
// screen, so they are kept outside the repository.
//
//   node test/walkthrough.mjs --url http://127.0.0.1:8433/ --out DIR [--themes dark,light] [--views desktop,phone]
//     [--product RH-20] [--image ID] [--steps N] [--jar FILE] [--internet ID] [--site ADDRESS]
//     [--installer FILE --pm FILE] [--gif FILE] [--parts main,own,internet] [--headful]
//
// - `--url`: the app's page (`/images/` is its origin's registry index);
// - `--product`: the main path's model (its first registry image downloaded, or `--image`'s);
// - `--steps`: the machine steps the phone runs before its screenshots (its idle screen);
// - `--jar`: a Java game installed beside the ringtone this script writes;
// - `--internet`: a registry image of RM-37 04.40 (`rm37-0440-r3-m<N>`) whose operator's internet takes the phone to
//   `--site` (default wap.test; the gateway's `NGFXE_GW_INTERNET` picks the canned internet or the real one);
// - `--installer`, `--pm`: a person's own package of the main path's model, built in the browser;
// - `--gif`: the main path as a GIF (Chrome's screencast, then ffmpeg on PATH);
// - `--parts`: the full pass's parts (all three by default).
//
// The shots go to DIR/<view>-<theme>/, numbered by step, from Home on a first visit to the operator's internet. The
// light theme and the phone's window take the main path's first steps.

import { spawnSync } from "node:child_process";
import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  answerStop,
  askStop,
  modelView,
  clickImage,
  clickSettled,
  choose,
  menuSection,
  openSite,
  newPhoneDialog,
  restoreSnapshot,
  setOption,
  showPhone,
  state,
  stateWhen,
  toModel,
  transferEnd,
  typeInto,
  pressTaken,
  startTaken,
} from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt = null) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const base = opt("--url");
const out = opt("--out");
if (!base || !out) {
  console.error("usage: node test/walkthrough.mjs --url URL --out DIR [options: the module's head]");
  process.exit(2);
}
const themes = opt("--themes", "dark,light").split(",");
const views = opt("--views", "desktop,phone").split(",");
/** The full pass's parts (`--parts`; the other passes take the main path's first scenes regardless). */
const parts = opt("--parts", "main,own,internet").split(",");
const product = opt("--product", "RH-20");
const steps = Number(opt("--steps", "300000000"));
const headful = args.includes("--headful");

const VIEWS = {
  desktop: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
  phone: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
};

/** A fresh browser on the app at `--url`, its theme chosen before its scripts run. */
async function page(theme, view) {
  const b = await launch({ headless: !headful, args: ["--mute-audio", "--hide-scrollbars"] });
  const errors = [];
  const p = await openPage(b.cdp, "about:blank", (l) => {
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
  });
  await p.send("Page.addScriptToEvaluateOnNewDocument", {
    source: `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(theme)}); } catch {}`,
  });
  await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: theme }] });
  await p.send("Emulation.setDeviceMetricsOverride", VIEWS[view]);
  if (VIEWS[view].mobile) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await p.send("Page.navigate", { url: base });
  await until(
    async () => {
      const s = await state(p).catch(() => null);
      return s && s.phase === "ready" && !s.model.scanning ? s : null;
    },
    120000,
    "Home",
  );
  return { b, p, errors };
}

/** One pass's screenshots: `shot(name)` writes DIR/<view>-<theme>/<NN>-<name>.png once the page settles. */
function shooter(p, dir) {
  mkdirSync(dir, { recursive: true });
  let n = 0;
  const shots = [];
  return {
    shots,
    async shot(name, settle = 500) {
      await sleep(settle);
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      const file = join(dir, `${String(++n).padStart(2, "0")}-${name}.png`);
      writeFileSync(file, Buffer.from(data, "base64"));
      shots.push(file);
      console.log(JSON.stringify({ shot: file }));
    },
  };
}

/** The page scrolled to its top (a new page's head in view). */
async function top(p) {
  await p.eval(`document.querySelector("main")?.scrollTo(0, 0); window.scrollTo(0, 0)`);
}

/** An element scrolled into the middle of the view. */
async function into(p, selector) {
  await p.eval(`document.querySelector(${JSON.stringify(selector)})?.scrollIntoView({ block: "center" })`);
}

/** The menu's section `name` (on a phone's window the menu is a sheet: opened first). */
async function inspector(p, name) {
  await menuSection(p, { Configuration: "config", Actions: "actions", Snapshots: "snapshots" }[name]);
  await sleep(400);
}

/** A ringtone a person might have: a short tune as a standard MIDI file (format 0, one track), written here. */
function ringtone(dir) {
  const notes = [76, 74, 66, 68, 73, 71, 62, 64, 71, 69, 61, 64, 69];
  const lens = [1, 1, 2, 2, 1, 1, 2, 2, 1, 1, 2, 2, 6];
  const ev = [0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20, 0x00, 0xc0, 0x00];
  const vlq = (v) => {
    const b = [v & 0x7f];
    for (v >>= 7; v > 0; v >>= 7) b.unshift((v & 0x7f) | 0x80);
    return b;
  };
  notes.forEach((nt, i) => {
    ev.push(0x00, 0x90, nt, 0x60, ...vlq(lens[i] * 120), 0x80, nt, 0x00);
  });
  ev.push(0x00, 0xff, 0x2f, 0x00);
  const len = ev.length;
  const bytes = [
    ...[0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 0, 240],
    ...[0x4d, 0x54, 0x72, 0x6b, (len >>> 24) & 0xff, (len >>> 16) & 0xff, (len >>> 8) & 0xff, len & 0xff],
    ...ev,
  ];
  const file = join(dir, "Walkthrough tune.mid");
  writeFileSync(file, Buffer.from(bytes));
  return file;
}

/** Chrome's screencast of the page while `run` runs: its frames (JPEG), each with its time. */
async function screencast(b, p, run) {
  const frames = [];
  const off = b.cdp.on((m) => {
    if (m.method === "Page.screencastFrame" && m.sessionId === p.sessionId) {
      frames.push({ t: Date.now(), data: m.params.data });
      p.send("Page.screencastFrameAck", { sessionId: m.params.sessionId }).catch(() => {});
    }
  });
  await p.send("Page.startScreencast", { format: "jpeg", quality: 70, maxWidth: 1440, everyNthFrame: 1 });
  try {
    return await run();
  } finally {
    await p.send("Page.stopScreencast").catch(() => {});
    off();
    p.frames = frames;
  }
}

/** A GIF of screencast frames (ffmpeg on PATH: frames sampled at 4 a second, 960 px wide); null where there is none. */
function gifOf(frames, file) {
  if (frames.length === 0) return "no frames";
  const work = join(tmpdir(), `ngfxe-walkthrough-gif-${process.pid}`);
  rmSync(work, { recursive: true, force: true });
  mkdirSync(work, { recursive: true });
  // a frame every 250 ms of the run (the last one before each instant), each still frame held as long as it showed
  const t0 = frames[0].t;
  const end = frames[frames.length - 1].t;
  let k = 0;
  let n = 0;
  for (let t = t0; t <= end + 1500; t += 250) {
    while (k + 1 < frames.length && frames[k + 1].t <= t) k++;
    writeFileSync(join(work, `f${String(n++).padStart(5, "0")}.jpg`), Buffer.from(frames[k].data, "base64"));
  }
  const ff = spawnSync(
    "ffmpeg",
    [
      "-y",
      "-loglevel",
      "error",
      "-framerate",
      "8",
      "-i",
      join(work, "f%05d.jpg"),
      "-vf",
      "scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128[p];[b][p]paletteuse=dither=bayer",
      file,
    ],
    { encoding: "utf8" },
  );
  rmSync(work, { recursive: true, force: true });
  if (ff.error || ff.status !== 0) return `ffmpeg: ${ff.error?.message ?? ff.stderr}`;
  return null;
}

/** The main path: a phone from a registry flash image to its snapshot restored. `full`: every scene; else the first
 *  ones (the light theme, a phone's window). */
async function mainPath(p, { shot }, full) {
  const s0 = await state(p);
  await until(() => p.eval(`!!document.querySelector("button[data-product]")`), 60000, "Start new's models");
  await sleep(800);
  await shot("home-first-visit");
  // the model's page, its registry image
  await toModel(p, product);
  await top(p);
  const row = await until(
    async () => {
      const s = await state(p);
      const rows = s?.images.rows.filter((r) => r.product === product) ?? [];
      // (the page lists one row per firmware: the image this build runs, where the registry has several)
      return opt("--image")
        ? (rows.find((r) => r.id === opt("--image")) ?? null)
        : (rows.find((r) => r.fits) ?? rows[0] ?? null);
    },
    60000,
    `an image of the registry of ${product}`,
  ).catch(() => null);
  await shot("model-page");
  if (!row) return { skipped: `no image of ${product} in the registry at ${base}` };
  await modelView(p, "image");
  await into(p, `[data-image="${row.id}"]`);
  // its Start: the image fetched first, in the row; then the new-phone dialog, its name, every setting closed
  await clickImage(p, row.id, "Start");
  await until(async () => (await state(p))?.images.transfers[row.id]?.kind !== undefined, 30000, "the download begun");
  await shot("downloading", 100);
  await transferEnd(p, row.id, "the download's end");
  await newPhoneDialog(p);
  await shot("downloaded");
  await typeInto(p, "new_phone_name", "My phone");
  await shot("new-phone");
  await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
  const running = await until(
    async () => {
      const s = await state(p);
      return s?.phone.open && s.phone.state === "running" && s.phone.steps >= steps ? s : null;
    },
    900000,
    `the phone past step ${steps}`,
  );
  await shot("running", 1200);
  const key = (await state(p)).phones.find((x) => x.name === "My phone")?.key ?? "";
  if (!full) {
    // Stop: the top bar's, or on a phone's window the menu's sheet's
    await askStop(p);
    await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
    await shot("stop-dialog");
    await answerStop(p, "Stop");
    return { phone: key, steps: running.phone.steps };
  }
  // its configuration: each option Live, On restart or Fixed
  await inspector(p, "Configuration");
  await shot("configuration");
  await choose(p, "battery", "cell");
  await until(() => p.eval(`!!document.querySelector("[data-restart-bar]")`), 10000, "the restart bar");
  await shot("restart-waits");
  await clickSettled(p, '[data-restart-bar="inline"] button', "Restart now");
  await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]')`), 10000, "Restart now's confirmation");
  await shot("restart-confirm");
  await clickSettled(p, '[role="alertdialog"] button', "Restart now");
  await until(
    async () => {
      const s = await state(p);
      return s?.phone.open && s.phone.state === "running" && s.phone.battery_cell === true ? s : null;
    },
    180000,
    "the phone running again",
  );
  // a ringtone installed (and a game, given one)
  await inspector(p, "Actions");
  await into(p, "[data-installable]");
  await shot("install-on-the-phone");
  const files = [ringtone(tmpdir()), ...(opt("--jar") ? [opt("--jar")] : [])];
  await p.setFiles("ngfxe_install", files);
  const installed = await until(
    async () => {
      const items = (await state(p))?.content.items ?? [];
      const ended = items.filter((i) => i.stage === "installed" || i.stage === "refused");
      return items.length >= files.length && ended.length === items.length ? items : null;
    },
    300000,
    "the install queue's end",
  ).catch(() => null);
  await shot("installed");
  // a snapshot by its name
  await inspector(p, "Snapshots");
  await typeInto(p, "snapshot_name", "Before the call");
  await clickSettled(p, 'form button[type="submit"]', "Save");
  await until(
    async () => {
      const s = await state(p);
      return (s?.snapshotsOf[key] ?? []).some((x) => x.name === "Before the call") ? true : null;
    },
    60000,
    "the snapshot listed",
  );
  await shot("snapshot-saved");
  // the side keys' buttons beside the case: the pointer on the volume rocker's upper half
  const rocker = await p.eval(`(() => {
    const el = document.querySelector('[data-pill] [data-key="volup"]');
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (rocker) {
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: rocker.x, y: rocker.y });
    await shot("side-key-near", 900);
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 20, y: 600 });
  }
  // Stop: its dialog; the phone switched off by its own power key, then stopped
  await askStop(p);
  await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
  await shot("stop-dialog");
  const t0 = Date.now();
  await answerStop(p, "Switch off and stop");
  // Home, whichever page it was started from
  const back = await stateWhen(p, (s) => !s.phone.open && s.route === "home", 60000, "Home again");
  const switchOffMs = Date.now() - t0;
  await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files saved");
  await shot("home-saved");
  // the instance again; its snapshot restored
  await showPhone(p, "My phone");
  await pressTaken(p, "button", "Start My phone", { what: "My phone's Start", taken: startTaken, refusal: true });
  await stateWhen(p, (s) => s.phone.open && s.phone.state === "running", 600000, "the instance running again");
  await inspector(p, "Snapshots");
  await until(
    () => p.eval(`!!document.querySelector('[aria-label="Before the call"] button')`),
    30000,
    "the snapshot in the Snapshots tab",
  );
  await restoreSnapshot(p, "Before the call");
  await stateWhen(p, (s) => s.phone.open && s.phone.state === "running", 120000, "the phone from its snapshot");
  await shot("restored", 1500);
  await clickSettled(p, "[data-top-bar] [data-way-home]", "All phones");
  await answerStop(p, "Stop");
  await stateWhen(p, (s) => !s.phone.open, 60000, "stopped");
  await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files saved");
  return {
    first_visit_models: (s0.support ?? []).map((m) => m.product),
    image: row.id,
    installed: installed?.map((i) => `${i.title}: ${i.words}`) ?? "not installed",
    switch_off_ms: switchOffMs,
    back_on: back.route,
  };
}

/** New phone from your own firmware: the files' zone; given a package, its files identified and built here. */
async function ownFirmware(p, { shot }) {
  await toModel(p, product);
  await modelView(p, "package");
  await into(p, "[data-firmware-drop]");
  await shot("own-firmware");
  const installer = opt("--installer");
  const pm = opt("--pm");
  if (!installer || !pm) return { skipped: "no --installer and --pm" };
  await p.setFiles("ngfxe_firmware", [installer, pm]);
  const offered = await until(
    async () => {
      const s = await state(p);
      return s?.offered.length === 2 && s.offered.every((f) => f.role !== null) ? s.offered : null;
    },
    300000,
    "the two files identified",
  );
  const build = offered.find((f) => f.role === "installer").builds[0];
  await into(p, `[data-build="${build}"]`);
  await shot("own-files");
  await clickSettled(p, `[data-build="${build}"] button`, "Build");
  const t0 = Date.now();
  const end = await until(
    async () => {
      const g = (await state(p))?.builds[build];
      return g && g.kind !== "running" ? g : null;
    },
    3600000,
    "the build's end",
  );
  await into(p, `[data-build="${build}"]`);
  await shot("built");
  return { build, end: end.kind, reference: end.reference ?? null, seconds: Math.round((Date.now() - t0) / 1000) };
}

/** The operator's internet and a site: a second phone (RM-37 04.40, `--internet`), *Enable internet* ticked in its
 *  configuration, the settings over the air saved, the site asked for. */
async function internet(p, { shot }) {
  const id = opt("--internet");
  if (!id) return { skipped: "no --internet ID" };
  const row = await until(
    async () => (await state(p))?.images.rows.find((r) => r.id === id) ?? null,
    60000,
    `${id} in the catalogue`,
  );
  await toModel(p, row.product);
  await modelView(p, "image");
  await into(p, `[data-image="${id}"]`);
  // its Start: the image fetched first; then its dialog, its sections closed (setting an option opens its own)
  await clickImage(p, id, "Start");
  await transferEnd(p, id, "the download's end");
  await newPhoneDialog(p);
  await typeInto(p, "new_phone_name", "Online phone");
  // a new phone's internet is on, through ngfxe's gateway on the web (direct, through this computer, in the desktop
  // app), as the form shows
  await setOption(p, "internet_host", true);
  await into(p, '[data-option="internet_host"]');
  await shot("internet-options");
  await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
  await stateWhen(p, (s) => s.phone.open && s.phone.state === "running", 600000, "the online phone running");
  const site = opt("--site", "wap.test");
  const snaps = {};
  const r = await openSite(p, site, async (name) => {
    if (name === "0-note") await shot("internet-settings");
    if (name === "4-typed") await shot("internet-typed");
    snaps[name] = true;
  });
  await shot("internet-site", 800);
  await clickSettled(p, "[data-top-bar] [data-way-home]", "All phones");
  await answerStop(p, "Stop");
  return { site, internet: r.net, still: r.still };
}

const report = [];
for (const view of views) {
  for (const theme of themes) {
    const full = view === "desktop" && theme === themes[0];
    const { b, p, errors } = await page(theme, view);
    const dir = join(out, `${view}-${theme}`);
    rmSync(dir, { recursive: true, force: true });
    const sh = shooter(p, dir);
    const t0 = Date.now();
    const pass = { view, theme };
    try {
      const gif = full ? opt("--gif") : null;
      if (!full || parts.includes("main")) {
        pass.main = gif ? await screencast(b, p, () => mainPath(p, sh, full)) : await mainPath(p, sh, full);
        if (gif) pass.gif = gifOf(p.frames ?? [], gif) ?? gif;
      }
      if (full) {
        if (parts.includes("own")) pass.own = await ownFirmware(p, sh).catch((e) => ({ error: String(e) }));
        if (parts.includes("internet"))
          pass.internet = await internet(p, sh).catch(async (e) => {
            await sh.shot("internet-failed").catch(() => {});
            return { error: String(e) };
          });
      }
    } catch (e) {
      pass.error = String(e);
      await sh.shot("failed").catch(() => {});
    } finally {
      pass.errors = errors;
      pass.seconds = Math.round((Date.now() - t0) / 1000);
      pass.shots = sh.shots.length;
      await b.close();
    }
    console.log(JSON.stringify(pass));
    report.push(pass);
  }
}
writeFileSync(join(out, "walkthrough.json"), `${JSON.stringify(report, null, 2)}\n`);
const listed = readdirSync(out);
console.log(JSON.stringify({ out, listed }));
