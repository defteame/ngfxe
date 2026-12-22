// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core's live camera and microphone in a real browser: the demo page (served at /core/ by `npm run preview`) in
// headless Chrome, whose camera and microphone are fake devices playing synthetic media the Rust test wrote — a moving
// pattern (a Y4M file) and a 1 kHz tone (a WAV file) — through the real paths: getUserMedia, `attachCamera`
// (MediaStreamTrackProcessor, the frames the core asks for) and `attachMic` (the `ngfxe-mic` worklet, its port given to
// the core). The page's core is made with its live media kept (`keepLiveInputs`, a log-taking tool's test entry, set
// before the page loads; never an app's), and a camera board's flash image is taken in through the page's picker and
// opened with its camera and microphone live; the camera's viewfinder (Menu › Media › Camera) is read
// back from the canvas the core draws into (the pattern's red half left of its blue half, its green square moving: read
// again until it has moved, at most `CAMERA_MOVES_MS` of wall time, since the camera's frames come at its own pace, not
// the machine's); the voice recorder (Menu › Media › Voice recorder › Record) records five seconds at real time; then
// Export phone instance's zip, whose replay log and live media (`replays/N/live/`) are written to `--out` for the Rust
// test to read (the samples the phone took in, the tone's frequency by Goertzel). Prints one JSON line; exits 0 when
// the browser's half passed.
//
//   node live-test.mjs --url http://127.0.0.1:PORT/ --die FILE --y4m FILE --wav FILE --out DIR
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { launch, openPage, sleep, until } from "../../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
/** How long the viewfinder's second read waits for the picture to move, ms of wall time: 30 of the fake camera's frames
 *  at its 15 a second. */
const CAMERA_MOVES_MS = 2000;

const url = opt("--url");
const die = opt("--die");
const y4m = opt("--y4m");
const wav = opt("--wav");
const out = opt("--out");
if (!url || !die || !y4m || !wav || !out) {
  console.error("usage: node live-test.mjs --url URL --die FILE --y4m FILE --wav FILE --out DIR");
  process.exit(2);
}

const b = await launch({
  args: [
    "--mute-audio",
    "--autoplay-policy=no-user-gesture-required",
    // the fake devices, granted without a prompt: the synthetic media play as the camera and the microphone
    "--use-fake-ui-for-media-stream",
    "--use-fake-device-for-media-stream",
    `--use-file-for-fake-video-capture=${y4m}`,
    `--use-file-for-fake-audio-capture=${wav}`,
  ],
});
const logs = [];
const errors = [];
const result = { ok: false, browser: b.product };
try {
  const p = await openPage(b.cdp, "about:blank", (l) => {
    logs.push(l);
    if (l.startsWith("exception") || l.startsWith("console.error")) {
      errors.push(l);
    }
  });
  // the page's core made as a log-taking tool makes it: the phones' live media kept beside their replay logs (the
  // core's test entry, set before the page loads; nothing on the page or in its address sets it)
  await p.send("Page.addScriptToEvaluateOnNewDocument", {
    source: "globalThis.ngfxeCoreTest = { keepLiveInputs: true };",
  });
  await p.send("Page.navigate", { url: new URL("core/", url).href });
  await until(() => p.eval("document.readyState === 'complete' && !!window.__demo"), 60000, "the core's page");
  const js = async (expression) => {
    const r = await p.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
      userGesture: true,
    });
    if (r.exceptionDetails) {
      throw new Error(`${expression}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    }
    return r.result.value;
  };
  const state = async () => {
    const s = await p.eval("window.__demo ? window.__demo.state() : null");
    return s ? JSON.parse(s) : null;
  };
  const steps = async () => (await state())?.status?.steps ?? 0;
  const hash = () => js("window.__demo.screenHash()");
  /** Runs until the step count passed `n` (polled: at real time, within a few million steps). */
  const runTo = (n, what) => until(async () => (await steps()) >= n, 600000, what);
  /** Until the screen changed from `before`, then 30 M steps more (a menu's icon never holds still, and a menu left
   *  alone long enough shows its help text instead). */
  const settle = async (before, what) => {
    const end = Date.now() + 120000;
    while ((await hash()) === before) {
      if (Date.now() > end) {
        throw new Error(`the screen did not change: ${what}`);
      }
      await sleep(50);
    }
    await runTo((await steps()) + 30_000_000, what);
  };
  // the page as it looks at each step, beside what comes out (a failure's evidence; synthetic media only)
  let shots = 0;
  const shot = async (what) => {
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    const path = join(out, "..", "shots", `${String(++shots).padStart(2, "0")}-${what}.png`);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, Buffer.from(data, "base64"));
  };
  const key = async (name) => {
    const i = await js(`window.__demo.core.face.names.indexOf(${JSON.stringify(name)})`);
    if (i < 0) {
      throw new Error(`the phone has no ${name} key`);
    }
    return i;
  };
  /** A key tapped (40 ms of the machine's time) and the screen let settle. */
  const tap = async (name) => {
    const before = await hash();
    await js(`window.__demo.core.command({ cmd: "hold", key: ${await key(name)}, ms: 40 })`);
    await settle(before, `after ${name}`);
    await shot(name);
  };
  /** A key tapped without waiting for the screen (a list's cursor, which a later key's screen proves). */
  const tapQuick = async (name) => {
    const at = await steps();
    await js(`window.__demo.core.command({ cmd: "hold", key: ${await key(name)}, ms: 40 })`);
    await runTo(at + 16_000_000, `after ${name}`);
    await shot(name);
  };

  const ready = await until(async () => (await state())?.ready, 60000, "the core's ready");
  result.ready = ready;
  await p.setFiles("images", [die]);
  const s1 = await until(
    async () => {
      const s = await state();
      return s && s.rows.some((r) => r.ok) ? s : null;
    },
    120000,
    "the die in the library",
  );
  const row = s1.rows.find((r) => r.ok);
  // the browser's camera and microphone: the fake devices, the permission granted; attached before any phone runs,
  // the core keeps them for every phone opened after
  result.attached = await js("window.__demo.attachLive(true, true)");
  // the fake microphone as the page hears it itself (an analyser on a stream of its own): what the phone should hear
  result.heard = await js(`(async () => {
    const raw = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
    const s = await navigator.mediaDevices.getUserMedia({ audio: raw });
    const c = new AudioContext();
    const a = c.createAnalyser();
    a.fftSize = 2048;
    c.createMediaStreamSource(s).connect(a);
    await new Promise((ok) => setTimeout(ok, 600));
    const b = new Float32Array(a.fftSize);
    a.getFloatTimeDomainData(b);
    const rms = Math.sqrt(b.reduce((x, v) => x + v * v, 0) / b.length);
    const out = { rms: Math.round(rms * 32768), state: c.state, rate: c.sampleRate };
    s.getTracks().forEach((t) => t.stop());
    await c.close();
    return out;
  })()`);
  /** The phone powered on with its camera and microphone live and their media kept, run to its idle screen. No operator
   *  network: 15 s after the phone registers its settings come ("Connection settings received"), at each start again, and
   *  that note over the idle screen would take the walk's keys (a host that polls late lets the boot run past it). */
  const patch = {
    camera: "live",
    mic_file: "live",
    sound: false,
    network: false,
  };
  const power = async () => {
    await js(`window.__demo.openWith(${JSON.stringify(row.key)}, ${JSON.stringify(patch)})`);
    const opened = await until(
      async () => {
        const s = await state();
        return s?.status?.live_camera && s.status.live_mic ? s : null;
      },
      60000,
      "the phone with its live sources",
    );
    // the boot at full speed; the keys at real time, where the page sees every few million steps
    await js(`window.__demo.core.command({ cmd: "full_speed", on: true })`);
    await runTo(400_000_000, "the boot");
    await js(`window.__demo.core.command({ cmd: "full_speed", on: false })`);
    await settle("", "the idle screen");
    await shot("idle");
    return { live_camera: opened.status.live_camera, live_mic: opened.status.live_mic };
  };
  const closed = async () => {
    await js("window.__demo.core.close()");
    await until(async () => (await state())?.states?.at(-1) === "closed", 60000, "the phone closed");
  };
  result.status = await power();
  // Menu > Media > Camera: the viewfinder
  await tap("lsk");
  for (let i = 0; i < 5; i++) {
    await tapQuick("down");
  }
  await tap("lsk");
  await tap("lsk");
  await tapQuick("lsk");
  await runTo((await steps()) + 150_000_000, "the viewfinder");
  const a = await js("window.__demo.colours()");
  const framesA = (await js("window.__demo.live()")).camera?.frames ?? null;
  await shot("viewfinder");
  await runTo((await steps()) + 26_000_000, "the viewfinder, later");
  // the second read waits for the picture to move: the camera's frames come at its own pace in wall time (Chrome's
  // fake camera plays the pattern at 15 frames a second), and the machine's 26 M steps may end inside one of them --
  // two reads of one picture. Read again until the green square moved (`moved`: the check below), at most
  // `CAMERA_MOVES_MS` of wall time, 30 of the camera's frames: a camera that does not move still fails, at that limit
  const moved = (x) => Math.abs(a.green[1] - x.green[1]) > 2;
  let c = await js("window.__demo.colours()");
  let reads = 1;
  const waitFrom = Date.now();
  while (!moved(c) && Date.now() - waitFrom < CAMERA_MOVES_MS) {
    await sleep(50);
    c = await js("window.__demo.colours()");
    reads++;
  }
  const waited = Date.now() - waitFrom;
  await shot("viewfinder-later");
  const live = (await js("window.__demo.live()")).camera;
  result.camera = {
    ...live,
    a,
    b: c,
    frames_a: framesA,
    frames_b: live?.frames ?? null,
    b_waited_ms: waited,
    b_reads: reads,
  };
  await closed();
  // a second session (a menu remembers its place): Menu > Media > Voice recorder > Record, five seconds at real
  // time, Stop
  await power();
  await tap("lsk");
  for (let i = 0; i < 5; i++) {
    await tapQuick("down");
  }
  await tap("lsk");
  await tapQuick("down");
  await tapQuick("down");
  await tap("lsk");
  await tap("lsk");
  const t0 = Date.now();
  await runTo((await steps()) + 65_000_000, "the recording");
  await shot("recording");
  await runTo((await steps()) + 65_000_000, "the recording, later");
  result.recorded_ms = Date.now() - t0;
  await tap("rsk");
  result.mic = (await js("window.__demo.live()")).mic;
  // what the core and the session said of the live sources
  result.said = await js(
    "[...window.__demo.seen.notices, ...window.__demo.seen.log].filter((l) => /live|camera|microphone|mic /i.test(l)).slice(-30)",
  );
  // paused, the phone makes no more files: the export waits for the core's keeper to write what it holds (the live
  // media's backlog)
  await js(`window.__demo.core.command({ cmd: "pause" })`);
  // the phone's folder as a zip: its newest replay's log and live media, for the Rust test
  const files = await js(`(async () => {
    const d = await window.__demo.core.exportPhone("");
    const z = new Uint8Array(await d.blob.arrayBuffer());
    const v = new DataView(z.buffer);
    const found = [];
    // a stored zip (src/emulator/libs/app/ngfxe-app-shell/src/zip.rs): local headers, one after another
    for (let at = 0; at + 30 <= z.length && v.getUint32(at, true) === 0x04034b50; ) {
      const size = v.getUint32(at + 18, true);
      const nlen = v.getUint16(at + 26, true);
      const xlen = v.getUint16(at + 28, true);
      const name = new TextDecoder().decode(z.subarray(at + 30, at + 30 + nlen));
      const data = z.subarray(at + 30 + nlen + xlen, at + 30 + nlen + xlen + size);
      const m = /\\/replays\\/(\\d+)\\/(session\\.ngrl|live\\/[^/]+)$/.exec(name);
      if (m) {
        let s = "";
        for (let i = 0; i < data.length; i += 0x8000) {
          s += String.fromCharCode(...data.subarray(i, i + 0x8000));
        }
        found.push({ replay: Number(m[1]), file: m[2], b64: btoa(s) });
      }
      at += 30 + nlen + xlen + size;
    }
    return found;
  })()`);
  // each replay's log and live media under `out/N/`
  for (const f of files) {
    const path = join(out, String(f.replay), f.file);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, Buffer.from(f.b64, "base64"));
  }
  const replays = [...new Set(files.map((f) => f.replay))].sort((x, y) => x - y);
  result.out = {
    dir: out,
    replays,
    logs: files.filter((f) => f.file === "session.ngrl").length,
    live: files.filter((f) => f.file.startsWith("live/")).length,
  };
  await closed();
  const s4 = await state();
  result.errors = [...errors, ...s4.errors];
  // the path the frames took (MediaStreamTrackProcessor where the page has it, else a video element) is in `attached`
  result.ok =
    result.attached.camera !== null &&
    result.attached.mic !== null &&
    result.camera.frames >= 10 &&
    result.camera.a.red[0] > 400 &&
    result.camera.a.blue[0] > 400 &&
    result.camera.a.red[1] < result.camera.a.blue[1] &&
    result.camera.a.green[0] > 20 &&
    result.camera.b.green[0] > 20 &&
    Math.abs(result.camera.a.green[1] - result.camera.b.green[1]) > 2 &&
    result.out.logs >= 2 &&
    result.out.live > 0 &&
    result.errors.length === 0;
} catch (e) {
  result.error = String(e?.stack ?? e);
  result.logs = logs.slice(-40);
} finally {
  await b.close();
}
console.log(JSON.stringify(result));
process.exit(result.ok ? 0 : 1);
