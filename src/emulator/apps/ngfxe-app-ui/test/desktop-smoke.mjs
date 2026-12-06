// SPDX-License-Identifier: MPL-2.0
// The desktop app's smoke (`docs/architecture/apps.md#the-desktop-app`): the shell (`ngfxe-desktop`) started with
// WebView2's remote debugging, its page (the web app) driven over the DevTools Protocol as the web tier drives Chrome
// (../../../../../tools/browser/cdp.mjs), through the app's test hooks (`window.__ngfxe`). For each runnable row the
// launcher lists, in each DSP mode, the page opens with `?dsp=MODE&power=KEY` (the app's own autostart) and the phone
// runs:
// - at full speed, the machine's speed over the steps from `--from` to `--steps` (crossing times interpolated between
//   the status's 20 ms samples, to set beside `ngfxe run --speed-every`'s), then over `--seconds` more (the idle
//   phone);
// - three seconds at real time (the host's sound: its device's rate, the ring's fill);
// - the screen as the web view shows it (a screenshot of the LCD's box: more than one colour);
// - a key held (the machine names it down) and let go.
//
// One JSON line per phone and mode, then a summary; exit 0 when all passed.
//
//   node test/desktop-smoke.mjs --exe PATH [--data DIR] [--modes hle,lle] [--only BUILD,...] [--from N] [--steps N]
//        [--seconds S] [--port P] [--cli NGFXE]
//
// `--cli NGFXE` (an `ngfxe` binary of the same build profile) runs
// `ngfxe run --flash IMAGE --steps N --speed-every FROM --dsp MODE` after each phone, on the same die and mode, and
// sets its speed beside the window's (`cli`, `ratio`: within 10 % of ngfxe run's on a quiet host; a shared host spreads
// wider).
//
// `--data DIR` is the shell's (`data/`, `config/`, `dies/` under it): a scratch folder whose `dies/` holds the die
// cache, so the person's phones are never touched. The shell is ended by closing its window as a person does (the
// phones' state kept).
//
// Then the host's own services (`--no-host-services` leaves them out): the capabilities the desktop's core announces
// (dialogs, cameras, DSP choice, registry, TCP links, content, export); the host's cameras and microphones as the
// page lists them at start (no prompt); an installed skin (the tests' drawn picture package under another id in the
// data folder's `config/skins/`) shown on an RH-20 from the command line (`?power=KEY&look=photo&skin=ID`), its picture
// reaching the page from the core as a blob message (a decoded `blob:` URL in the `<img>`); the desktop's words (the
// header's, the drop hint's, a phone card menu's *Open folder*); then the shell started again with
// `IMAGE --window 2 --look drawn`: the phone powered on by itself at that scale, drawn. File dialogs and drops are
// tested by tests/tests/desktop_core.rs, not here.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { attachPage, sleep, startWebView, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : dflt;
};
const exe = opt("exe", null);
if (!exe) {
  console.error(
    "usage: node test/desktop-smoke.mjs --exe PATH [--data DIR] [--modes hle,lle] [--only B,…] [--steps N]",
  );
  process.exit(2);
}
const data = opt("data", null);
const modes = opt("modes", "hle,lle").split(",");
const only = opt("only", "")
  .split(",")
  .filter((s) => s !== "");
const from = Number(opt("from", "100000000"));
const steps = Number(opt("steps", "600000000"));
const seconds = Number(opt("seconds", "5"));
const port = Number(opt("port", "9333"));
const cli = opt("cli", null);
const hostServices = !args.includes("--no-host-services");
const origin = "http://tauri.localhost";
/** The installed skin the host checks show (the tests' drawn picture package under another id). */
const SKIN_ID = "smoke-rh20-front";

/** The shell, its WebView2 listening for DevTools on `port`; `more`: its command line after `--data`. */
function startShell(more = []) {
  return startWebView(exe, [...(data ? ["--data", data] : []), ...more], { port });
}

/** The page's DevTools session (the shell's one window). */
function attach() {
  return attachPage(port, origin, { ms: 60000 });
}

/** The screen as the web view shows it: how many colours its LCD box has. */
async function screenColours(p) {
  const r = await p.eval(`(() => {
    const el = document.querySelector("[data-lcd]") ?? document.querySelector("canvas");
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { x: b.left, y: b.top, width: b.width, height: b.height, scale: 1 };
  })()`);
  if (!r || r.width === 0) return 0;
  const { data: b64 } = await p.send("Page.captureScreenshot", { format: "png", clip: r });
  const { px } = pngPixels(Buffer.from(b64, "base64"));
  const seen = new Set();
  for (let i = 0; i < px.length && seen.size < 64; i += 4) seen.add((px[i] << 16) | (px[i + 1] << 8) | px[i + 2]);
  return seen.size;
}

const CTRL = 2;
const KEY_M = { code: "KeyM", key: "m", windowsVirtualKeyCode: 77 };
const DIGIT_5 = { code: "Digit5", key: "5", text: "5", windowsVirtualKeyCode: 53 };

/** `ngfxe run`'s speed over the steps from `from` to `steps` on the same die and mode (its `--speed-every FROM`
 *  periods: the first ends at `from`, the run's line at `steps`). */
function cliSpeed(die, mode) {
  const out = spawnSync(
    cli,
    ["run", "--flash", die, "--steps", String(steps), "--speed-every", String(from), "--dsp", mode],
    {
      encoding: "utf8",
      maxBuffer: 1 << 26,
    },
  );
  const text = `${out.stdout}${out.stderr}`;
  const lines = text.split(/\r?\n/);
  const wall = (l) => Number(/wall time \(([0-9.]+) s\)/.exec(l)?.[1] ?? NaN);
  const first = lines.find((l) => l.startsWith("speed     step "));
  const run = lines.find((l) => l.startsWith("speed     the run, "));
  if (!first || !run) return null;
  const s = wall(run) - wall(first);
  return s > 0 ? { steps_per_s: Math.round((steps - from) / s), wall_s: wall(run) } : null;
}

/** Ctrl+M, the window's full-speed switch. */
async function fullSpeed(p) {
  const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17 };
  await p.key(ctrl, true, { modifiers: CTRL });
  await p.key(KEY_M, true, { modifiers: CTRL });
  await p.key(KEY_M, false, { modifiers: CTRL });
  await p.key(ctrl, false);
}

/** The phone's key `name` held, in the machine's view (`keys_down`, a bit a key). */
const isDown = (s, name) => {
  const i = s.phone.names.indexOf(name);
  return i >= 0 && Math.floor(s.phone.keys_down / 2 ** i) % 2 === 1;
};

/** One phone in one mode: what it came to. */
async function one(p, row, mode) {
  const r = { build: row.name, key: row.key, mode, ok: false };
  const t0 = Date.now();
  await p.send("Page.navigate", { url: `${origin}/index.html?dsp=${mode}&power=${encodeURIComponent(row.key)}` });
  const running = await until(
    async () => {
      const s = await p.state().catch(() => null);
      if (s?.phone.open && s.phone.state.startsWith("failed")) throw new Error(`the phone failed: ${s.phone.state}`);
      return s?.phone.open && s.phone.state === "running" && s.phone.steps > 0 ? s : null;
    },
    180000,
    `${row.name} (${mode}) running`,
  );
  r.power_on_ms = Date.now() - t0;
  r.dsp = running.dsp;
  // full speed at once; the steps from `from` to `steps` timed
  await fullSpeed(p);
  await until(async () => (await p.state()).phone.fast, 10000, "full speed");
  const samples = [];
  for (;;) {
    const s = await p.state();
    samples.push([s.phone.steps, performance.now()]);
    if (s.phone.steps >= steps) break;
    if (samples.length > 60000) throw new Error(`${row.name} (${mode}) did not reach step ${steps}`);
    await sleep(20);
  }
  const at = (n) => {
    for (let i = 1; i < samples.length; i++) {
      const [s1, t1] = samples[i];
      const [s0, t0_] = samples[i - 1];
      if (s1 >= n) return s1 === s0 ? t1 : t0_ + ((n - s0) * (t1 - t0_)) / (s1 - s0);
    }
    return null;
  };
  const ta = at(from);
  const tb = at(steps);
  r.boot =
    ta !== null && tb !== null && tb > ta
      ? { from, to: steps, steps_per_s: Math.round(((steps - from) * 1000) / (tb - ta)) }
      : null;
  const a = await p.state();
  const t1 = performance.now();
  await sleep(seconds * 1000);
  const b = await p.state();
  r.idle = {
    steps_per_s: Math.round(((b.phone.steps - a.phone.steps) * 1000) / (performance.now() - t1)),
    speed_pct: b.phone.speed_pct,
  };
  // real time again: the host's sound (its device, the ring filling), the speed the pacer holds
  await fullSpeed(p);
  await until(async () => !(await p.state()).phone.fast, 10000, "real time");
  await sleep(3000);
  const rt = await p.state();
  const audio = rt.core?.stats?.driver?.audio ?? {};
  r.sound = { device_rate: audio.device_rate ?? 0, produced: audio.produced ?? 0, fill: audio.fill ?? 0 };
  r.realtime_speed_pct = rt.phone.speed_pct;
  // the screen as shown, a key held and let go
  r.colours = await screenColours(p);
  await p.key(DIGIT_5, true);
  r.key_down = await until(async () => isDown(await p.state(), "5"), 10000, "the key 5 down").then(
    () => true,
    () => false,
  );
  await p.key(DIGIT_5, false);
  r.key_up = await until(async () => !isDown(await p.state(), "5"), 10000, "the key 5 up").then(
    () => true,
    () => false,
  );
  if (cli) {
    r.cli = cliSpeed(row.key, mode);
    if (r.cli && r.boot) r.ratio = Math.round((r.boot.steps_per_s / r.cli.steps_per_s) * 100) / 100;
  }
  r.errors = p.errors.splice(0);
  r.ok = r.colours > 1 && r.key_down && r.key_up && r.sound.device_rate > 0 && r.errors.length === 0;
  return r;
}

/** The tests' drawn picture package (`src/emulator/libs/app/ngfxe-skin/tests/fixtures/drawn-phone/`, fitting the
 *  RH-20), copied into the data folder's `config/skins/` as `SKIN_ID`. */
function installSkin() {
  if (!data) return false;
  const here = dirname(fileURLToPath(import.meta.url));
  const from = join(here, "..", "..", "..", "libs", "app", "ngfxe-skin", "tests", "fixtures", "drawn-phone");
  const to = join(data, "config", "skins", SKIN_ID);
  if (!existsSync(join(from, "skin.json"))) return false;
  mkdirSync(to, { recursive: true });
  // the manifest is JSON and the picture the cutout, a lossless WebP (its original is kept outside the package)
  const json = readFileSync(join(from, "skin.json"), "utf8").replace('"id": "drawn-phone"', `"id": "${SKIN_ID}"`);
  writeFileSync(join(to, "skin.json"), json);
  cpSync(join(from, "main-front.webp"), join(to, "main-front.webp"));
  cpSync(join(from, "README.md"), join(to, "README.md"));
  return true;
}

/** Whether a phone card's menu offers *Open folder* (`host_files`): the menu (`src/features/home/PhoneList.tsx`) is
 *  opened with the mouse (Radix opens on the pointer's press), looked in, and closed with Escape. */
async function showItsFiles(p) {
  const more = await p.eval(`(() => {
    const b = [...document.querySelectorAll("button")].find((b) =>
      (b.getAttribute("aria-label") ?? "").startsWith("Actions for "),
    );
    if (!b) return null;
    b.scrollIntoView({ block: "center" });
    const r = b.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  })()`);
  if (!more) return false;
  for (const type of ["mousePressed", "mouseReleased"]) {
    await p.send("Input.dispatchMouseEvent", { type, x: more.x, y: more.y, button: "left", clickCount: 1 });
  }
  const shown = await until(
    async () =>
      (await p.eval(
        `[...document.querySelectorAll('[role="menuitem"]')].some((e) => e.textContent.includes("Open folder"))`,
      )) || null,
    5000,
    "a phone card's menu with Open folder",
  ).catch(() => false);
  const esc = { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 };
  await p.key(esc, true);
  await p.key(esc, false);
  return shown === true;
}

/** The host's own services on the running shell: what they came to. */
async function hostChecks(p, rows) {
  const r = { group: "host", ok: false };
  const s = await p.state();
  r.capabilities = s.capabilities;
  const want = [
    "export",
    "premade",
    "content",
    "host_dialogs",
    "host_capture",
    "host_dsp",
    "image_server",
    "tcp_links",
  ];
  r.capabilities_ok = want.every((c) => s.capabilities.includes(c)) && !s.capabilities.includes("import");
  r.devices = { cameras: s.live.camera.devices, mics: s.live.mic.devices };
  r.words = await p.eval(`(() => ({
    welcome: document.body.innerText.includes("stays on this computer"),
    drop: document.body.innerText.includes("onto this window"),
  }))()`);
  r.words.folder = await showItsFiles(p);
  const rh20 = rows.find((e) => e.name.includes("rh20"));
  if (rh20) {
    await p.send("Page.navigate", {
      url: `${origin}/index.html?power=${encodeURIComponent(rh20.key)}&look=photo&skin=${SKIN_ID}`,
    });
    const running = await until(
      async () => {
        const st = await p.state().catch(() => null);
        return st?.phone.open && st.phone.state === "running" ? st : null;
      },
      180000,
      "the RH-20 with the installed skin running",
    );
    const img = await until(
      async () =>
        p.eval(`(() => {
          const i = document.querySelector("img[src^='blob:']");
          return i && i.complete && i.naturalWidth > 0 ? { src: i.src.slice(0, 5), w: i.naturalWidth } : null;
        })()`),
      30000,
      "the installed skin's picture",
    ).catch(() => null);
    r.skin = { skin: running.phone.skin, photo: running.phone.photo, img };
    await p.send("Page.navigate", { url: `${origin}/index.html` });
    await sleep(2000);
  }
  r.errors = p.errors.splice(0);
  r.ok =
    r.capabilities_ok &&
    r.words.welcome &&
    r.words.drop &&
    r.words.folder &&
    (rh20 === undefined || (r.skin.skin === SKIN_ID && r.skin.photo && r.skin.img !== null)) &&
    r.errors.length === 0;
  return r;
}

/** The command line: the shell started with `IMAGE --window 2 --look drawn`. */
async function cliChecks(image) {
  const r = { group: "command line", ok: false };
  const shell = startShell([image, "--window", "2", "--look", "drawn"]);
  try {
    const p = await attach();
    const running = await until(
      async () => {
        const st = await p.state().catch(() => null);
        return st?.phone.open && st.phone.state === "running" ? st : null;
      },
      180000,
      "the command line's phone running",
    );
    r.phone = {
      scale: running.phone.scale,
      fit: running.phone.fit,
      photo: running.phone.photo,
      look: running.phone.look,
    };
    r.errors = p.errors.splice(0);
    r.ok = running.phone.scale === 2 && !running.phone.fit && !running.phone.photo && r.errors.length === 0;
    await p.send("Page.navigate", { url: `${origin}/index.html` }).catch(() => {});
    await sleep(2000);
    await p.close();
  } catch (e) {
    r.error = e instanceof Error ? e.message : String(e);
    r.shell = shell.tail();
  } finally {
    shell.proc.kill();
    await sleep(1000);
  }
  return r;
}

async function main() {
  const skin = hostServices && installSkin();
  const shell = startShell();
  let failed = 0;
  const results = [];
  try {
    const p = await attach();
    const s = await until(
      async () => {
        const st = await p.state().catch(() => null);
        return st && st.phase === "ready" && !st.model.scanning ? st : null;
      },
      180000,
      "the app's launcher, its images identified",
    );
    console.log(JSON.stringify({ images: s.firmwareImages.length, storage: s.storage, sources: s.model.sources }));
    // each runnable flash image, named by its factory build (else its file name)
    const rows = s.firmwareImages
      .filter((i) => i.why === null)
      .map((i) => ({ key: i.key, name: i.build || i.key.split(/[\\/]/).pop() }))
      .filter((r) => only.length === 0 || only.some((o) => r.name.includes(o)));
    for (const row of rows) {
      for (const mode of modes) {
        let r;
        try {
          r = await one(p, row, mode);
        } catch (e) {
          r = { build: row.name, mode, ok: false, error: e instanceof Error ? e.message : String(e) };
        }
        if (!r.ok) failed++;
        results.push(r);
        console.log(JSON.stringify(r));
      }
    }
    // the last phone closed as a person closes the window: the shell asked to end
    await p.send("Page.navigate", { url: `${origin}/index.html` }).catch(() => {});
    await sleep(2000);
    if (hostServices) {
      await until(async () => (await p.state())?.phase === "ready", 60000, "the launcher again");
      const r = await hostChecks(p, skin ? rows : []);
      if (!r.ok) failed++;
      results.push(r);
      console.log(JSON.stringify(r));
    }
    await p.close();
  } catch (e) {
    failed++;
    console.log(JSON.stringify({ ok: false, error: e instanceof Error ? e.message : String(e), shell: shell.tail() }));
  } finally {
    shell.proc.kill();
  }
  const image = results.find((r) => r.ok && r.key)?.key;
  if (hostServices && image) {
    await sleep(1000);
    const r = await cliChecks(image);
    if (!r.ok) failed++;
    results.push(r);
    console.log(JSON.stringify(r));
  }
  console.log(JSON.stringify({ summary: { phones: results.length, failed } }));
  process.exit(failed === 0 ? 0 : 1);
}

await main();
