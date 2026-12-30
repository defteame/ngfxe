// SPDX-License-Identifier: MPL-2.0
// The web app's own page in headless Chrome with a phone paced at real time, as a person uses it: the scenes of a
// file, each from a held state loaded into the running phone (*Load snapshot file…*) with its keys pressed as a person
// presses them, and what the page's counters say of it: the guest time reached against the wall's, each guest second's
// speed, the pacer's re-anchors and the sound's gaps (the driver's model of the ring, kinds 11 and 12, and the audio
// worklet's own, kinds 1 to 3).
//
//   node paced.mjs --dist DIR --die DIR --scenes FILE.json [--out FILE.json] [--queue MS] [--query K=V] [--family NAME]
//                  [--frame-limit] [--profile DIR [--profile-scene NAME,...]] [--card FILE] [--shots DIR]
//                  [--fake-camera] [--trace] [--speed-on NAME]... [--speed-off NAME]... [--sessions N]
//
// The build in DIR is served on a free loopback port with its own headers (`_headers`: cross-origin isolated), and the
// app opened with every family offered and LLE mode (`?flag.models.early=on&flag.models.next=on&dsp=lle`). The die's
// folder (a die cache's `<build>/r<N>/final.nor`, with the files beside it named by their slots: `final.nand`, a card's
// `final.mmc`) is imported as a person picks a folder, made into a phone and started; each scene then loads its held
// state, which must have been made from the same die, with the same card in where it was made with one (`--card FILE`: a card's
// image, put in before the phone starts as a person does it: the phone's menu, *Memory card…*, *Card image…*). A scene
// is `{ "name", "snapshot", "from" (the held state's step), "steps" (the stretch), "keys" (`STEP:KEY[:HOLD]`, steps
// from power-on, the hold 3 M steps unless given) }`; one with no snapshot (the file's first) runs from power-on, the
// phone as started. The keys go to the page as the built-in keyboard map has them
// (Space select, F1 and F2 the soft keys, F3 send, the arrows, the digits), each when the phone's guest time is due:
// the page's status comes four times a second, so the time is taken forward from the last status at the wall's pace.
// `--queue MS` sets the page's sound queue (0 off, 400, 800, 1500, 2000, or `adaptive`; the browser's default 1500, kept
// per browser as `ngfxe.audioQueue`) before the page loads; left out, the page's own. `--query K=V[&K=V]` adds to the
// page's query (a build's own settings; `audio.floor=MS` and `audio.armed=MS`, a run's key floor and adaptive cushion).
//
// Each scene also reports what Chrome's processes spent (`SystemInfo.getProcessInfo`, CPU seconds by the process's
// kind) and the page's main thread (`Performance.getMetrics`: its tasks, scripts, layout and style). `--profile DIR`
// writes the CPU profiles of the page's main thread and the core's worker over each scene (`--profile-scene`: only
// those named) as `DIR/NAME-page.cpuprofile` and `NAME-worker.cpuprofile`. Headless Chrome's frame clock runs
// unlimited (`--disable-frame-rate-limit`, as the page tests run it); `--frame-limit` keeps its own (10 Hz).
//
// Chrome runs with its sound muted (the worklet still renders) and no autoplay gate, so the page's sound plays as it
// would for a person who clicked.
//
// Each scene also reports where the renderer's time went (`split`): the machine (the core worker's time inside its
// run, and the block makers' on the second worker), the worker's own work around the run (the sound, the frames, the
// status, the events, the kept state), the page's main thread, and the rest of the renderer (the audio worklet's thread
// among it), each in seconds over the scene. `--shots DIR` keeps the phone's screen as the page shows it at each scene's
// end (`DIR/NAME.png`) with the cells a scene of the heavy load draws on its bottom rows read from it (`cells`), and
// the page's haptics then (`haptics`: the vibra's facts). `--fake-camera` gives Chrome a fake camera, allowed without a
// prompt, so a phone that asks for this computer's camera gets its live frames.
//
// The keys go one at a time, as a person presses them: a press once the page's status shows its step reached, never
// before (the status is at most a quarter of a second old, so a press lands at most that late); its release once a
// status shows the release's step reached and MIN_HOLD_MS of wall have passed since the press, or its whole hold of
// wall, whichever comes first (so no hold shrinks to nothing, and late statuses never pile the presses up behind each
// other). A press sent from a guess of the guest's time could land early, on a screen before the one it was meant for.
//
// `--trace` keeps in each scene's result what the sound's gaps can be held to (`trace`): the driver's timeline (its
// rows, a tenth of a second of wall each: the slices and the longest, the yields, the compiles, the ring's fill, the
// pacer's lag), every gap since the held state loaded (start, length, kind) on the same clock, and each key as it went
// (the status's step then). Each result also has `keys_late`: each press's steps past its own when it went.
//
// A day's file (`../days`, `day.mjs`) is a scene too, alone (`--scenes days/6220.json`): from power-on, with the calls
// that ring it (`calls`: `{ "at" (steps), "from" }`), each made as a person makes one (*Phone › Incoming
// call…*, *Call the phone*) with the dialog opened a few seconds before its step; and the page's screen kept at each
// step of its `shots` where `--shots` is given. `--family NAME` is the family whose module the page starts with
// (`tiku` unless given; `upp`: the page's own first modules).
//
// `--speed-on NAME` and `--speed-off NAME` turn a speed switch of the node on or off for the run, by the node's name
// (the 6230's `ngfxe-node-tiku/src/levers.rs`), as `scene_speed` takes them; each result names them.
//
// `--sessions N` runs the file's scenes N times in one browser, each time after a stop and a reload of the page and in a
// new phone made of the same image: the first with nothing kept of the firmware's code, the next with what the browser
// kept from those before (the profile of the DSPs' translators), as a next visit begins. Each result has its `session`.
//
// `--chrome-arg ARG` starts Chrome with one more argument: `--disable-direct-composition` where the computer's screen is
// off (headless Chrome else draws ten frames a second there). Each result has the page's drawing rate (`draws`, frames a
// second): on Home before the phone starts, and after the last scene with the phone running. No scene is measured while
// its rate is read.
import { createServer } from "node:http";
import { readdirSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, extname, join, resolve } from "node:path";
import { launch, openPage, sleep, until } from "../../../browser/cdp.mjs";
import { siteHeaders } from "../../../browser/site-headers.mjs";
import {
  click,
  clickSettled,
  forgetPhone,
  makePhone,
  phoneMenu,
  powerOn,
  state,
  stop,
} from "../../../../src/emulator/apps/ngfxe-app-ui/test/drive.mjs";
import { png, strip } from "./cells.mjs";

/** Steps a guest second (the 6230's 26 MHz step). */
const HZ = 26_000_000;
/** A key's hold when its spelling gives none, steps (`ngfxe run --keys`' default). */
const HOLD = 3_000_000;
/** The shortest hold of wall a key gets, milliseconds: two scans of the keypad and the way to the worker. */
const MIN_HOLD_MS = 60;

const USAGE =
  "usage: node paced.mjs --dist DIR --die DIR --scenes FILE.json [--out FILE.json] [--queue MS] [--query K=V] " +
  "[--family NAME] [--frame-limit] [--profile DIR [--profile-scene NAME,...]] [--card FILE] [--shots DIR] " +
  "[--fake-camera] [--trace] [--speed-on NAME]... [--speed-off NAME]... [--sessions N] [--chrome-arg ARG]...";
const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : null;
};
const dist = opt("--dist");
const die = opt("--die");
const scenesFile = opt("--scenes");
const out = opt("--out");
const queue = opt("--queue");
const query = opt("--query");
const family = opt("--family") ?? "tiku";
const profileDir = opt("--profile");
const profiled = (opt("--profile-scene") ?? "").split(",").filter((x) => x !== "");
const frameLimit = args.includes("--frame-limit");
const card = opt("--card");
const shots = opt("--shots");
if (shots !== null) await mkdir(shots, { recursive: true });
const fakeCamera = args.includes("--fake-camera");
const trace = args.includes("--trace");
/** Chrome's further arguments (`--chrome-arg`). */
const chromeArgs = args.flatMap((a, i) => (a === "--chrome-arg" ? [args[i + 1]] : []));
/** The node's speed switches of the run, by the node's names, as the page's flags send them. */
const speed = args.flatMap((a, i) =>
  a === "--speed-on" || a === "--speed-off" ? [{ name: args[i + 1], on: a === "--speed-on" }] : [],
);
const sessions = Number(opt("--sessions") ?? 1);
if (!dist || !die || !scenesFile || !Number.isInteger(sessions) || sessions < 1) {
  console.error(USAGE);
  process.exit(2);
}
const scenes = [JSON.parse(await readFile(scenesFile, "utf8"))].flat();

/** A phone key as the built-in keyboard map presses it: the DevTools' key event's fields. */
const PC_KEYS = {
  select: { code: "Space", key: " ", windowsVirtualKeyCode: 32 },
  lsk: { code: "F1", key: "F1", windowsVirtualKeyCode: 112 },
  rsk: { code: "F2", key: "F2", windowsVirtualKeyCode: 113 },
  send: { code: "F3", key: "F3", windowsVirtualKeyCode: 114 },
  end: { code: "F4", key: "F4", windowsVirtualKeyCode: 115 },
  up: { code: "ArrowUp", key: "ArrowUp", windowsVirtualKeyCode: 38 },
  down: { code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 },
  left: { code: "ArrowLeft", key: "ArrowLeft", windowsVirtualKeyCode: 37 },
  right: { code: "ArrowRight", key: "ArrowRight", windowsVirtualKeyCode: 39 },
};
for (let d = 0; d <= 9; d++) {
  PC_KEYS[String(d)] = { code: `Digit${d}`, key: String(d), windowsVirtualKeyCode: 48 + d };
}
PC_KEYS.star = { code: "NumpadMultiply", key: "*", windowsVirtualKeyCode: 106 };

/** A count as `--keys` spells it (`430M`, `1.5G`, `40K`, digits). */
function count(s) {
  const m = /^([\d.]+)([KMG]?)$/i.exec(s);
  if (!m) throw new Error(`not a step count: ${s}`);
  const mul = { "": 1, K: 1e3, M: 1e6, G: 1e9 }[m[2].toUpperCase()];
  return Math.round(Number(m[1]) * mul);
}

/** A scene's keys as presses by step, each with its hold (steps). */
function keyPresses(spec) {
  const ks = [];
  for (const k of (spec ?? "").split(",").filter((x) => x !== "")) {
    const [at, name, hold] = k.split(":");
    const pc = PC_KEYS[name];
    if (!pc) throw new Error(`no PC key for the phone's ${name}`);
    ks.push({ step: count(at), hold: hold ? count(hold) : HOLD, pc, name });
  }
  return ks.sort((a, b) => a.step - b.step);
}

// the build, served as its host serves it
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ini": "text/plain; charset=utf-8",
};
const headersOf = siteHeaders(resolve(dist));
const server = createServer(async (req, res) => {
  const asked = decodeURIComponent(new URL(req.url, "http://x").pathname);
  const headers = headersOf(asked);
  let path = asked.replace(/^\/+/, "");
  if (path === "" || path.endsWith("/")) path += "index.html";
  if (path.split(/[\\/]/).some((p) => p === ".." || p.includes(":"))) {
    res.writeHead(403, headers).end();
    return;
  }
  try {
    const body = await readFile(join(dist, path));
    res.writeHead(200, {
      ...headers,
      "Content-Type": TYPES[extname(path)] ?? "application/octet-stream",
      "Cache-Control": "no-cache",
    });
    res.end(body);
  } catch {
    res.writeHead(404, headers).end();
  }
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}/app/`;

/** What the page's counters say now: the phone's steps and guest time, the core's last report. */
const READ = `(() => {
  const s = window.__ngfxe.state();
  const st = s.core && s.core.stats;
  return {
    steps: s.phone.open ? s.phone.steps : null,
    guest_ms: s.phone.open ? s.phone.guest_ms : null,
    vibra: s.phone.open ? !!s.phone.vibra : null,
    light: s.phone.open ? s.phone.display_light : null,
    state: s.phone.open ? s.phone.state : null,
    speed_pct: s.phone.open ? s.phone.speed_pct : null,
    reanchors: st && st.driver ? st.driver.reanchors : null,
    underruns: st && st.driver && st.driver.audio ? st.driver.audio.underrun_events : null,
    gaps: st && st.gaps ? st.gaps : [],
    run_us: st ? st.run_us : null,
    live_frames: st ? st.live_frames : null,
    compile_us: st && st.xlat_compile_us !== undefined && st.xlat_compile_us !== null ? st.xlat_compile_us : 0,
    maker_us: st && st.maker_us !== undefined && st.maker_us !== null ? st.maker_us : 0,
    work_us: st && st.parts
      ? st.parts.audio_us + st.parts.events_us + st.parts.frame_us + st.parts.status_us + st.parts.persist_us
      : null,
    notice: s.notice ? String(s.notice.text ?? "") : null,
    notice_id: s.notice ? s.notice.id : null,
  };
})()`;

/** The driver's timeline rows in the core's last report (`--trace`; read every tenth look, the rows overlap). */
const READ_ROWS = `(() => {
  const s = window.__ngfxe.state();
  const st = s.core && s.core.stats;
  return st && st.rows ? st.rows : [];
})()`;

/** Each Chrome process's CPU time by its kind (browser, renderer, GPU, utility), seconds. */
async function processCpu(cdp) {
  const { processInfo } = await cdp.send("SystemInfo.getProcessInfo");
  const by = {};
  for (const x of processInfo) by[x.type] = (by[x.type] ?? 0) + x.cpuTime;
  return by;
}

/** The page's own counters (`Performance.getMetrics`): its main thread's tasks, scripts, layouts and styles, seconds,
 *  and the renderer's thread and process CPU time. */
const METRICS = [
  "TaskDuration",
  "ScriptDuration",
  "LayoutDuration",
  "RecalcStyleDuration",
  "TaskOtherDuration",
  "ThreadTime",
  "ProcessTime",
  "LayoutCount",
  "RecalcStyleCount",
];
async function pageMetrics(p) {
  const { metrics } = await p.send("Performance.getMetrics");
  return Object.fromEntries(metrics.filter((m) => METRICS.includes(m.name)).map((m) => [m.name, m.value]));
}

/** The CPU profiles of the page's main thread and the core's worker over a scene (`--profile`): started now, the
 *  returned function stops both into `DIR/NAME-page.cpuprofile` and `NAME-worker.cpuprofile`. */
async function startProfiles(b, p, name) {
  const w = p
    .workers()
    .reverse()
    .find((x) => x.type === "worker" && /worker-(lle|tiku|wd2|upp-omap1)/.test(x.url));
  // each target's own session: the page's, the worker's
  const on = [["page", (m, a) => p.send(m, a)], ...(w ? [["worker", (m, a) => b.cdp.send(m, a, w.session)]] : [])];
  for (const [, send] of on) {
    await send("Profiler.enable", {});
    await send("Profiler.setSamplingInterval", { interval: 500 });
    await send("Profiler.start", {});
  }
  return async () => {
    for (const [what, send] of on) {
      const { profile } = await send("Profiler.stop", {});
      await writeFile(join(profileDir, `${name}-${what}.cpuprofile`), JSON.stringify(profile));
    }
  };
}

/** The guest's lead of a call's dialog over the call, steps: time to open the menu and the dialog. */
const CALL_LEAD = 3 * HZ;

/** *Phone › Incoming call…* on the phone's page, open with the caller's number typed; asked again where a press took
 *  nothing (the page still moving). */
async function callDialog(p, from) {
  const open = () => p.eval(`!!document.querySelector('[role="dialog"] input[name="from"]')`);
  for (let i = 0; i < 3 && !(await open()); i++) {
    await clickSettled(p, '[role="menubar"] button', "Phone");
    await clickSettled(p, '[role="menuitem"]', "Incoming call", 3000).catch(() => null);
    await until(open, 3000, "the call's dialog").catch(() => null);
  }
  await p.eval(`(() => {
    const e = document.querySelector('[role="dialog"] input[name="from"]');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(e, ${JSON.stringify(from)});
    e.dispatchEvent(new Event("input", { bubbles: true }));
  })()`);
}

/** The call made, and the keyboard the phone's again: a dialog gives the focus back to the menu's button. */
async function callMade(p) {
  await click(p, '[role="dialog"] button', "Call the phone");
  await until(() => p.eval(`!document.querySelector('[role="dialog"]')`), 5000, "the call's dialog gone");
  await p.eval(`document.activeElement?.blur()`);
}

/** The phone's screen as the page shows it, at `file`: the LCD's box captured at four of its pixels to the phone's one,
 *  so each cell is read from its middle. */
async function shoot(p, file) {
  const box = await p.eval(`(() => {
    const b = document.querySelector("[data-lcd]").getBoundingClientRect();
    return { x: b.left, y: b.top, width: b.width, height: b.height };
  })()`);
  const { data } = await p.send("Page.captureScreenshot", {
    format: "png",
    clip: { ...box, scale: 512 / box.width },
  });
  await writeFile(file, Buffer.from(data, "base64"));
}

/** The frames the page draws in a second. */
const DRAWS = `new Promise((ok) => {
  let first = null;
  let n = 0;
  const frame = (t) => {
    if (first === null) first = t;
    else n += 1;
    if (t - first < 1000) requestAnimationFrame(frame);
    else ok(Math.round((n * 10000) / (t - first)) / 10);
  };
  requestAnimationFrame(frame);
})`;

/** The app opened, its phones and flash images listed. */
async function openApp(p) {
  const flags = "flag.models.early=on&flag.models.next=on&dsp=lle";
  await p.send("Page.navigate", { url: `${base}?${flags}${query ? `&${query}` : ""}` });
  await until(
    async () => {
      const s = await state(p);
      return s && s.phase === "ready" && !s.model.scanning ? s : null;
    },
    120000,
    "the app's Home",
  );
}

/** A new phone made of `image`, `--card`'s card in it, and started. */
async function startPhone(p, image) {
  const phone = await makePhone(p, image);
  if (card !== null) await cardIn(p, phone);
  await powerOn(p, 1, phone.name);
  return phone;
}

/** The memory card put in as a person does before starting the phone: its menu's *Memory card…*, *Card image…* with the
 *  card's image. */
async function cardIn(p, phone) {
  await phoneMenu(p, phone.name, "Memory card", { done: `!!document.querySelector("[data-memory-card]") || null` });
  const { root } = await p.send("DOM.getDocument", { depth: -1, pierce: true });
  const { nodeId } = await p.send("DOM.querySelector", {
    nodeId: root.nodeId,
    selector: `input[aria-label="A card's image"]`,
  });
  if (!nodeId) throw new Error("no card image's file input in the Memory card dialog");
  await p.send("DOM.setFileInputFiles", { nodeId, files: [resolve(card)] });
  await until(
    () =>
      p.eval(
        `(() => { const e = document.querySelector("[data-card-in]"); return e && e.dataset.cardIn !== "" ? e.textContent : null; })()`,
      ),
    120000,
    "the card in the phone",
  );
  await click(p, "[role=dialog] button", "Close");
  await until(() => p.eval(`!document.querySelector("[data-memory-card]") || null`), 10000, "the dialog closed");
}

/** The next session (`--sessions`): the phone stopped, which writes what is kept of it, the page loaded anew, and a new
 *  phone of the same image started. */
async function nextSession(p, key) {
  await stop(p);
  forgetPhone();
  await openApp(p);
  const image = (await state(p)).firmwareImages.find((i) => i.key === key && i.why === null);
  if (!image) throw new Error(`no flash image ${key} after the page was loaded anew`);
  return startPhone(p, image);
}

const results = [];
const b = await launch({
  args: [
    "--mute-audio",
    ...chromeArgs,
    ...(fakeCamera ? ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] : []),
    "--autoplay-policy=no-user-gesture-required",
    "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2",
  ],
  // `--frame-limit`: headless Chrome's own frame clock (10 Hz), else unlimited
  unthrottled: !frameLimit,
});
let code = 0;
try {
  const logs = [];
  const p = await openPage(b.cdp, "about:blank", (l) => logs.push(l));
  // what the page keeps per browser before it loads: the family whose module its core runs (`ngfxe.family`: a browser
  // that holds a 6230 starts the TIKU module at once, which takes the die in and runs it), the sound queue as a person
  // chose it, and no fast start, which a phone whose start is slow has by itself: a day goes at the phone's own speed
  const kept = {
    "ngfxe.start.fast": "off",
    ...(family === "upp" ? {} : { "ngfxe.family": family }),
    ...(queue === null ? {} : { "ngfxe.audioQueue": queue === "adaptive" ? "adaptive" : String(Number(queue)) }),
  };
  await p.send("Page.addScriptToEvaluateOnNewDocument", {
    source: `try { for (const [k, v] of Object.entries(${JSON.stringify(kept)})) localStorage.setItem(k, v); } catch {}`,
  });
  if (speed.length > 0) {
    // the page's `hello` to its core, with the switches after its flags' own
    await p.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function (m, ...rest) {
          const c = m?.command;
          const speed = [...(c?.speed ?? []), ...${JSON.stringify(speed)}];
          return post.call(this, c?.type === "hello" ? { ...m, command: { ...c, speed } } : m, ...rest);
        };
      })()`,
    });
  }
  await openApp(p);
  // the die's folder as a person picks it (*Import folder*): a die cache's `final.nor` and the media beside it, taken
  // in by their places (a lone file is judged as a flash image, and a NAND or a card's file is none)
  if (!readdirSync(die, { recursive: true }).some((f) => basename(f) === "final.nor")) {
    throw new Error(`no final.nor in ${die}`);
  }
  const before = (await state(p)).firmwareImages.map((i) => i.key);
  await p.setFiles("ngfxe_folder", [resolve(die)]);
  const listed = await until(
    async () => {
      const s = await state(p);
      return s && !s.model.scanning && s.firmwareImages.some((i) => i.why === null && !before.includes(i.key))
        ? s
        : null;
    },
    300000,
    "the die among the flash images",
  ).catch(async (e) => {
    // what the page lists instead: each image's key and why it cannot run, and the notice it shows
    const s = await state(p);
    const seen = (s?.firmwareImages ?? []).map((i) => ({ key: i.key, why: i.why, product: i.product }));
    throw new Error(
      `${e.message}: the page lists ${JSON.stringify(seen)}; its notice ${JSON.stringify(s?.notice ?? null)}`,
    );
  });
  const image = listed.firmwareImages.find((i) => i.why === null && !before.includes(i.key));
  const draws = { home: await p.eval(DRAWS), end: null };
  const phone = await startPhone(p, image);
  console.log(`page      ${image.product}: ${image.key} imported, ${phone.name} running`);
  let session = 1;
  for (const [n, sc] of Array.from({ length: sessions }, (_, i) => scenes.map((sc) => [i + 1, sc])).flat()) {
    const r = { name: sc.name, ...(sessions > 1 ? { session: n } : {}) };
    try {
      if (n !== session) {
        session = n;
        const next = await nextSession(p, image.key);
        console.log(`page      session ${n}: ${next.name} running`);
      }
      // a scene with no held state runs from power-on (the file's first: the phone as started)
      const from = sc.snapshot ? sc.from : 0;
      if (sc.snapshot) {
        const n0 = (await p.eval(READ)).notice_id;
        await p.setFiles("ngfxe_snapshot", [resolve(sc.snapshot)]);
        // the held state loaded, as the page says it (a refusal is the scene's error: a held state made with other
        // options than the page's phone has, its network's sections), and the phone running on from its step
        await until(
          async () => {
            const x = await p.eval(READ);
            if (x.notice_id !== n0 && x.notice !== null && x.notice.startsWith("Snapshot not loaded")) {
              throw new Error(x.notice);
            }
            const loaded = x.notice_id !== n0 && x.notice === "Snapshot loaded";
            return loaded && x.state === "running" && x.steps >= from && x.steps < from + 26_000_000 ? x : null;
          },
          120000,
          `${sc.name}'s held state loaded`,
        );
      }
      const presses = keyPresses(sc.keys);
      // what the browser's processes and the page's main thread spend over the scene, and its profiles where asked
      await p.send("Performance.enable", { timeDomain: "threadTicks" });
      const cpu0 = await processCpu(b.cdp);
      const pm0 = await pageMetrics(p);
      const stopProfiles =
        profileDir !== null && (profiled.length === 0 || profiled.includes(sc.name))
          ? await startProfiles(b, p, sc.name)
          : null;
      const end = from + count(String(sc.steps));
      const series = [];
      // the vibra's and the display light's samples over the scene: how often the motor ran, the brightest light
      const felt = { reads: 0, vibra: 0, light: 0 };
      const gaps = new Map();
      // `--trace`: the timeline's rows, each once by its end, and each key as it went
      const rows = new Map();
      const sent = [];
      let looks = 0;
      let first = null;
      let last = null;
      // the keys (the module head): the next press, and the one held until its release is due
      let next = 0;
      let held = null;
      // the calls (the module head): the next, and whether its dialog is open; the screens still to keep
      const calls = (sc.calls ?? []).map((c) => ({ at: count(String(c.at)), from: c.from }));
      const looksAt = shots === null ? [] : (sc.shots ?? []).map((x) => count(String(x))).sort((a, c) => a - c);
      let asked = false;
      for (;;) {
        const now = performance.now();
        const x = await p.eval(READ);
        for (const g of x.gaps) gaps.set(`${g.t}:${g.kind}`, g);
        if (trace && looks++ % 10 === 0) for (const row of await p.eval(READ_ROWS)) rows.set(row.t, row);
        if (first === null) first = { ...x, wall: now };
        if (last === null || x.guest_ms !== last.guest_ms) last = { ...x, wall: now };
        series.push([now, x.guest_ms, x.steps]);
        felt.reads += 1;
        if (x.vibra) felt.vibra += 1;
        if (typeof x.light === "number" && x.light > felt.light) felt.light = x.light;
        if (
          held !== null &&
          ((now - held.downAt >= MIN_HOLD_MS && x.steps !== null && x.steps >= held.step + held.hold) ||
            now - held.downAt >= (held.hold / HZ) * 1000)
        ) {
          await p.key(held.pc, false);
          sent.push({ name: held.name, down: false, at: held.step, steps: x.steps });
          held = null;
        }
        if (held === null && next < presses.length && x.steps !== null && x.steps >= presses[next].step) {
          const k = presses[next++];
          await p.key(k.pc, true);
          held = { ...k, downAt: performance.now() };
          sent.push({ name: k.name, down: true, at: k.step, steps: x.steps });
        }
        if (calls.length > 0 && held === null && !asked && x.steps >= calls[0].at - CALL_LEAD) {
          await callDialog(p, calls[0].from);
          asked = true;
        }
        if (asked && x.steps >= calls[0].at) {
          await callMade(p);
          sent.push({ name: "call", down: true, at: calls[0].at, steps: x.steps });
          calls.shift();
          asked = false;
        }
        if (looksAt.length > 0 && x.steps >= looksAt[0]) {
          await shoot(p, join(shots, `${sc.name}-${String(looksAt.shift()).padStart(11, "0")}.png`));
        }
        if (x.steps >= end) break;
        if (now - first.wall > 600_000) throw new Error(`${sc.name}: ten minutes of wall and not done`);
        await sleep(20);
      }
      if (held !== null) await p.key(held.pc, false);
      if (trace) for (const row of await p.eval(READ_ROWS)) rows.set(row.t, row);
      if (stopProfiles !== null) await stopProfiles();
      if (shots !== null) {
        // the screen as the page shows it, its cells read; the vibra's facts
        const file = join(shots, `${sc.name}.png`);
        await shoot(p, file);
        r.cells = strip(png(await readFile(file)));
        r.haptics = await p.eval(`(() => { const h = window.__ngfxe.haptics; return h ? h() : null; })()`);
      }
      const cpu1 = await processCpu(b.cdp);
      const pm1 = await pageMetrics(p);
      const cpu = Object.fromEntries(Object.keys(cpu1).map((k) => [k, cpu1[k] - (cpu0[k] ?? 0)]));
      const page = Object.fromEntries(Object.keys(pm1).map((k) => [k, pm1[k] - (pm0[k] ?? 0)]));
      const wall = (last.wall - first.wall) / 1000;
      const guest = (last.guest_ms - first.guest_ms) / 1000;
      // each guest second's wall time, where the series crosses it
      const windows = [];
      let w0 = null;
      for (const [t, g] of series) {
        if (g === null) continue;
        if (w0 === null) w0 = [t, g];
        else if (g - w0[1] >= 1000) {
          windows.push((g - w0[1]) / (t - w0[0]));
          w0 = [t, g];
        }
      }
      const byKind = {};
      // the gaps the core reported since the held state loaded (its reports hold the latest few, each once by its start)
      const before = new Set(first.gaps.map((g) => `${g.t}:${g.kind}`));
      for (const [id, g] of gaps) {
        if (before.has(id)) continue;
        const k = (byKind[g.kind] ??= { n: 0, ms: 0 });
        k.n += 1;
        k.ms += g.len / 1000;
      }
      // where the renderer's time went, seconds: the machine, the worker's own work, the page's main thread, the rest
      const us = (k) => (last[k] !== null && first[k] !== null ? (last[k] - first[k]) / 1e6 : null);
      const machine = us("run_us");
      const maker = us("maker_us");
      const work = us("work_us");
      const compile = us("compile_us");
      const main = page.ThreadTime ?? null;
      const rend = cpu.renderer ?? null;
      const split = {
        machine,
        maker,
        compile,
        work,
        page: main,
        rest:
          rend !== null && machine !== null && main !== null
            ? rend - machine - (maker ?? 0) - (work ?? 0) - main
            : null,
        gpu: cpu.gpu ?? null,
        browser: cpu.browser ?? null,
      };
      Object.assign(r, {
        split,
        // the host camera's frames the phone was given (Chrome's fake camera with `--fake-camera`)
        live_frames:
          last.live_frames !== null && first.live_frames !== null ? last.live_frames - first.live_frames : null,
        wall_s: wall,
        guest_s: guest,
        x: guest / wall,
        windows,
        reanchors: last.reanchors !== null && first.reanchors !== null ? last.reanchors - first.reanchors : null,
        underruns: last.underruns !== null && first.underruns !== null ? last.underruns - first.underruns : null,
        gaps: byKind,
        keys_late: sent.filter((k) => k.down).map((k) => (k.steps ?? k.at) - k.at),
        ...(trace
          ? {
              trace: {
                rows: [...rows.values()].sort((a, c) => a.t - c.t),
                gaps: [...gaps.entries()].filter(([id]) => !before.has(id)).map(([, g]) => g),
                keys: sent,
              },
            }
          : {}),
        vibra_share: felt.reads > 0 ? felt.vibra / felt.reads : null,
        light_max: felt.light,
        cpu,
        page,
      });
      const sorted = [...windows].sort((a, c) => a - c);
      console.log(
        `scene     ${sc.name}: ${guest.toFixed(2)} gs in ${wall.toFixed(2)} s: ${(guest / wall).toFixed(3)}x real time; ` +
          `seconds: median ${sorted[Math.floor(sorted.length / 2)]?.toFixed(3)}, worst ${sorted[0]?.toFixed(3)}; ` +
          `re-anchors ${r.reanchors}; the worklet's underruns ${r.underruns}; gaps ${JSON.stringify(byKind)}`,
      );
      const sec = (v) => (v ?? 0).toFixed(2);
      console.log(
        `cpu       ${sc.name}: ${Object.entries(cpu)
          .map(([k, v]) => `${k} ${sec(v)} s`)
          .join(
            ", ",
          )}; the page's main thread: tasks ${sec(page.TaskDuration)} s (scripts ${sec(page.ScriptDuration)}, ` +
          `layout ${sec(page.LayoutDuration)}, style ${sec(page.RecalcStyleDuration)}, other ${sec(page.TaskOtherDuration)}), ` +
          `its thread ${sec(page.ThreadTime)} s, the renderer ${sec(page.ProcessTime)} s`,
      );
      console.log(
        `split     ${sc.name}: the machine ${sec(split.machine)} s (the blocks' compiles on its worker ` +
          `${sec(split.compile)} s; makers ${sec(split.maker)} s), the worker's work ` +
          `${sec(split.work)} s, the page ${sec(split.page)} s, the renderer's rest (audio among it) ${sec(split.rest)} s, ` +
          `GPU ${sec(split.gpu)} s, browser ${sec(split.browser)} s` +
          (r.cells !== undefined ? `; cells ${JSON.stringify(r.cells)}` : ""),
      );
    } catch (e) {
      r.error = e instanceof Error ? e.message : String(e);
      console.log(`scene     ${sc.name}: ${r.error}`);
      code = 1;
    }
    results.push(speed.length > 0 ? { ...r, speed, draws } : { ...r, draws });
  }
  draws.end = await p.eval(DRAWS);
  console.log(`draws     ${draws.home} frames a second on Home, ${draws.end} after the last scene`);
} catch (e) {
  console.error(`paced.mjs: ${e instanceof Error ? e.stack : String(e)}`);
  code = 1;
} finally {
  await b.close().catch(() => {});
  server.close();
}
if (out) await writeFile(out, JSON.stringify(results, null, 1));
process.exit(code);
