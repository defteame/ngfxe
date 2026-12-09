// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core in a real browser: the demo page (src/emulator/libs/app/ngfxe-core/demo, built by `cargo xtask web` and
// served at /core/ beside the web app by `npm run preview`) in headless Chrome, driven over the DevTools Protocol
// (tools/browser/cdp.mjs, the web build's driver): the core's worker and module start under the page's CSP; a flash
// image taken in through the page's picker; a phone opened, run at full speed to the idle screen; the LCD read back
// from the canvas the core draws into (its size the LCD's × 2, a picture, not a blank); NumpadMultiply pressing `*`
// through `attachKeyboard` (kept from the browser), the web's pause (Alt+Shift+P) recognised and run; the sound's
// worklet loaded and reporting; a screenshot and a snapshot brought out of the browser's storage as downloads and found
// in Export phone's zip; a key map checked (a good text, a bad one) and neither written nor used; every view of every
// built-in picture look the phone's face lists fetchable as `skinImageUrl` names it (its package's cutout, a lossless
// WebP, decoded at the manifest's size); and first, at full speed from power-on, the storage under stress: rounds of a
// snapshot and Export phone while the session's logs are written: no file refused or left unwritten, the replay log and
// the image in every zip and never the session's lines, each snapshot's download within 5 s. The page's own downloads are denied (they would land in the
// person's Downloads folder). Prints one JSON line; exits 0 when it passed.
//
//   node demo-test.mjs --url http://127.0.0.1:PORT/ --die FILE [--steps N]
import { launch, openPage, sleep, until } from "../../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const url = opt("--url");
const die = opt("--die");
const steps = Number(opt("--steps", "250000000"));
if (!url || !die) {
  console.error("usage: node demo-test.mjs --url URL --die FILE [--steps N]");
  process.exit(2);
}

const b = await launch({ args: ["--mute-audio", "--autoplay-policy=no-user-gesture-required"] });
const logs = [];
const errors = [];
const result = { ok: false, browser: b.product };
try {
  // the page's downloads (the demo saves every one it is given) go nowhere: the test reads them from the core's
  // events, and a browser left to itself saves them in the person's own Downloads folder
  await b.cdp.send("Browser.setDownloadBehavior", { behavior: "deny" });
  const p = await openPage(b.cdp, new URL("core/", url).href, (l) => {
    logs.push(l);
    if (l.startsWith("exception") || l.startsWith("console.error")) {
      errors.push(l);
    }
  });
  const state = async () => {
    const s = await p.eval("window.__demo ? window.__demo.state() : null");
    return s ? JSON.parse(s) : null;
  };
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
  const ready = await until(async () => (await state())?.ready, 60000, "the core's ready");
  result.ready = ready;
  // a die through the page's own picker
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
  await js(`window.__demo.open(${JSON.stringify(row.key)})`);
  await js(`window.__demo.core.command({ cmd: "full_speed", on: true })`);
  // the storage under stress: at full speed from power-on, while the session's logs are written slice after slice, rounds
  // of a snapshot and Export phone — no file refused or left unwritten, the replay log in every zip, each snapshot's
  // download come at once
  result.stress = await js(`(async () => {
    const c = window.__demo.core;
    const out = { rounds: [], errors: [] };
    const off = c.on("notice", (n) => { if (n.error) out.errors.push(n.text); });
    for (let i = 0; i < 4; i++) {
      const t0 = performance.now();
      let snap = null;
      const offDl = c.on("download", (d) => { if (snap === null && d.name.endsWith(".snap")) snap = performance.now() - t0; });
      c.command({ cmd: "save_snapshot" });
      const z = await c.exportPhone("");
      const names = new TextDecoder("latin1").decode(new Uint8Array(await z.blob.arrayBuffer()));
      const exported = performance.now() - t0;
      for (let k = 0; k < 100 && snap === null; k++) await new Promise((ok) => setTimeout(ok, 50));
      offDl();
      out.rounds.push({
        export_ms: Math.round(exported),
        snapshot_ms: snap === null ? null : Math.round(snap),
        replay: names.includes("/session.ngrl"),
        log: names.includes("/session.log"),
        die: names.includes("/media/upp.nor"),
      });
    }
    off();
    return out;
  })()`);
  const t0 = Date.now();
  const s2 = await until(
    async () => {
      const s = await state();
      return s?.status && s.status.steps >= steps ? s : null;
    },
    900000,
    `the phone past step ${steps}`,
  );
  result.run = { steps: s2.status.steps, ms: Date.now() - t0 };
  await js(`window.__demo.core.command({ cmd: "full_speed", on: false })`);
  await sleep(500);
  // the LCD as the canvas shows it
  const s3 = await state();
  result.display = s3.display;
  result.lcd = s3.face.lcd;
  result.pixels = await js("window.__demo.pixels()");
  // NumpadMultiply through attachKeyboard, then the web's pause
  await js("document.getElementById('lcd').focus()");
  const star = 2 ** s3.face.names.indexOf("*");
  const numStar = {
    code: "NumpadMultiply",
    key: "*",
    windowsVirtualKeyCode: 106,
    nativeVirtualKeyCode: 106,
    location: 3,
  };
  await p.key(numStar, true, { text: "*" });
  const held = await until(
    async () => {
      const s = await state();
      return s?.status && Math.floor(s.status.keys_down / star) % 2 === 1 ? s : null;
    },
    10000,
    "the phone's * down",
  );
  await p.key(numStar, false);
  await until(
    async () => {
      const s = await state();
      return s?.status && Math.floor(s.status.keys_down / star) % 2 === 0 ? s : null;
    },
    10000,
    "the phone's * up",
  );
  result.keydown = held.keys.filter((k) => k.code === "NumpadMultiply" && k.down).pop() ?? null;
  const alt = { code: "AltLeft", key: "Alt", windowsVirtualKeyCode: 18, location: 1 };
  const shift = { code: "ShiftLeft", key: "Shift", windowsVirtualKeyCode: 16, location: 1 };
  const kp = { code: "KeyP", key: "P", windowsVirtualKeyCode: 80 };
  await p.key(alt, true, { modifiers: 1 });
  await p.key(shift, true, { modifiers: 9 });
  await p.key(kp, true, { modifiers: 9 });
  await p.key(kp, false, { modifiers: 9 });
  await p.key(shift, false, { modifiers: 1 });
  await p.key(alt, false);
  const paused = await until(
    async () => {
      const s = await state();
      return s?.status?.paused ? s : null;
    },
    10000,
    "the pause",
  );
  result.shortcuts = paused.shortcuts;
  await js(`window.__demo.core.command({ cmd: "resume" })`);
  // the sound: the worklet (the ?worker&url bundle) under the page's CSP, its counters back through the core
  await js(
    "(async () => { const c = new AudioContext(); await window.__demo.core.attachAudio(c); await c.resume(); })()",
  );
  const heard = await until(
    async () => {
      const s = await state();
      return s?.stats?.driver?.audio?.device_rate > 0 ? s : null;
    },
    30000,
    "the worklet's counters",
  );
  result.audio = heard.stats.driver.audio;
  // what the browser's storage keeps, brought out: a screenshot and a snapshot as downloads, both in the export's zip
  const before = (await state()).downloads.length;
  await js(`window.__demo.core.command({ cmd: "screenshot", scale: 2 })`);
  await js(`window.__demo.core.command({ cmd: "save_snapshot" })`);
  result.downloads = await until(
    async () => {
      const d = (await state()).downloads.slice(before);
      return d.some((x) => x.name.endsWith(".png")) && d.some((x) => x.name.endsWith(".snap")) ? d : null;
    },
    60000,
    "the screenshot's and the snapshot's downloads",
  );
  result.zip = await js(`(async () => {
    const d = await window.__demo.core.exportPhone("");
    const text = new TextDecoder("latin1").decode(new Uint8Array(await d.blob.arrayBuffer()));
    const names = [...text.matchAll(/[A-Za-z0-9._-]+\\/(?:snapshots|screenshots)\\/[A-Za-z0-9._-]+?\\.(?:snap|png)/g)];
    return { name: d.name, type: d.blob.type, size: d.blob.size, entries: [...new Set(names.map((m) => m[0]))] };
  })()`);
  const inZip = (file) => result.zip.entries.some((e) => e.endsWith(`/${file}`));
  // the key map checked as an editor would, neither written nor used
  result.keymap = await js(`(async () => {
    const c = window.__demo.core;
    const text = c.keymapText();
    // the text in use passes (a [keys] section alone would not: the desktop's shortcuts it keeps include Ctrl+T and
    // Alt+F4, which a browser keeps from a page and [shortcuts.web] moves); a key the web does not know fails
    const good = await c.checkKeymap(text ?? "");
    const bad = await c.checkKeymap("[keys]\\nNoSuchCode = 5\\n");
    return { good: good.errors, bad: bad.errors, kept: c.keymapText() === text };
  })()`);
  // the looks' pictures as the page fetches them: every view of every built-in picture look the opened phone's face
  // lists, named by `skinImageUrl` from the face's own `Skin` and `SkinView` (its package's id and its picture's file —
  // the cutout, a lossless WebP — under `skins/<package>/`), decoded at its manifest's size (a driver that asks with a
  // file alone gets `skins/undefined/…: 404`)
  result.skins = await js(`(async () => {
    const face = window.__demo.core.face;
    const pictures = (face?.skins ?? []).filter((s) => s.kind === "picture" && !s.installed);
    const out = [];
    for (const s of pictures) {
      for (const v of s.views) {
        const u = window.__demo.skinImageUrl(s, v);
        out.push({ id: s.package + "/" + s.id + ":" + v.id, url: u, size: v.size, ...(await window.__demo.image(u)) });
      }
    }
    return out;
  })()`);
  const s4 = await state();
  result.errors = [...errors, ...s4.errors];
  result.ok =
    result.display?.width === 2 * result.lcd[0] &&
    result.display?.height === 2 * result.lcd[1] &&
    result.pixels.width === result.display.width &&
    result.pixels.colours > 2 &&
    result.pixels.lit > 0 &&
    result.keydown?.prevented === true &&
    result.shortcuts.includes("pause") &&
    result.audio.device_rate > 0 &&
    result.downloads.some((d) => d.name.endsWith(".png") && d.type === "image/png" && inZip(d.name)) &&
    result.downloads.some((d) => d.name.endsWith(".snap") && d.size > 0 && inZip(d.name)) &&
    result.zip.type === "application/zip" &&
    result.keymap.good.length === 0 &&
    result.keymap.bad.length > 0 &&
    result.keymap.kept &&
    result.skins.length > 0 &&
    result.skins.every((k) => k.width === k.size[0] && k.height === k.size[1]) &&
    result.stress.errors.length === 0 &&
    result.stress.rounds.every((r) => r.replay && !r.log && r.die && r.snapshot_ms !== null && r.snapshot_ms < 5000) &&
    result.errors.length === 0;
} catch (e) {
  result.error = String(e?.stack ?? e);
  result.logs = logs.slice(-40);
} finally {
  await b.close();
}
console.log(JSON.stringify(result));
process.exit(result.ok ? 0 : 1);
