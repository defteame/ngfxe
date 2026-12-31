// SPDX-License-Identifier: MPL-2.0
// The firmware studio's desktop program end to end: `ngfxe-fw-studio` (built with feature `test-host`) started with
// WebView2's remote debugging, its page driven over the DevTools Protocol (./studio-drive.mjs) with the mouse and read
// from the DOM and `window.__ngfxeStudio.state()`. What a person does outside the page goes through the program's
// `test_host` command: dialogs answered from a script queued before the click, drops played as Tauri's come. Every file
// is in scratch folders outside the repository (`--data`, the die cache `NGFXE_CACHE`, exports), except the one export
// refused inside the repository's work tree.
//
//   node test/studio-desktop-e2e.mjs --exe PATH --data DIR --die FILE --installer FILE --phone FILE --picture FILE
//        --cache DIR --out DIR --repo DIR [--port P] [--timeout-ms N]
//
// The steps, one program then another over the same `--data`:
//
//   start     the installer's MCU image named on the command line (`PATH#!/@overlay!/Disk1/@is/mcu.bin`): the page
//             ready on the native host (its capabilities: the host's dialogs and paths, saves, the recent list, the
//             die cache, Quit), the node selected
//   window    (tools/browser/desktop-window.mjs, the desktop app's own checks) the window's
//             title the page's (a new one followed, the program's name after it), its title bar's theme and ground
//             the page's in light, dark and the system's, each kept (`studio/window.toml`), its first size 1400 x 900 and
//             its least 640 x 560 (the host's), the web view's own keys and menu kept from it but where wanted; the title
//             and the theme put back
//   open      Open… answered by the script with the die's path: its regions listed (MCU, hole, PPM window, PMM
//             category 0); the dialog asked as *Open a firmware file*
//   drop      a copy of the die dropped on the window by its path (Tauri's drop): opened as a root of its own
//   cache     File › Dies (the scratch cache's die): opened
//   export    the die exported through the save dialog to the scratch folder, byte for byte (the dialog offered the
//             node's name); an export answered inside the repository's work tree refused, nothing written there
//   phone     a phone's flash image (./studio-phone.mjs): its files listed, a picture drawn and saved, all of them saved
//             through the save dialog, the image held against the die
//   quit      File › Quit: the program ends (exit 0), and its web view's browser after it: the DevTools port answers
//             nothing for a second, within 10 s of the Quit (one that stays longer is the program's fault, said as such);
//             how long it took is in the step
//   recent    a second program over the same `--data`, no input: File › Open recent lists the die (studio.json kept),
//             and opens it; Quit. Its page is attached only through a browser that is not the first one (another
//             socket, another process): a late answer of the first is never attached
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, readFileSync, statSync } from "node:fs";
import { basename, join, resolve } from "node:path";

import { attachPage, sleep, startWebView } from "../../../../../tools/browser/cdp.mjs";
import { windowChecks } from "../../../../../tools/browser/desktop-window.mjs";
import { studioDriver } from "./studio-drive.mjs";
import { phoneSteps } from "./studio-phone.mjs";

const args = process.argv.slice(2);
const opt = (n, d = null) => {
  const i = args.indexOf(n);
  return i >= 0 ? args[i + 1] : d;
};
const exe = opt("--exe");
const data = opt("--data");
const die = opt("--die") && resolve(opt("--die"));
const installer = opt("--installer") && resolve(opt("--installer"));
const phone = opt("--phone") && resolve(opt("--phone"));
const picture = opt("--picture") && resolve(opt("--picture"));
const cache = opt("--cache") && resolve(opt("--cache"));
const out = opt("--out") && resolve(opt("--out"));
const repo = opt("--repo") && resolve(opt("--repo"));
const port = Number(opt("--port", "9445"));
const timeoutMs = Number(opt("--timeout-ms", "120000"));
const origin = "http://tauri.localhost";
const steps = [];
const log = [];

const sha = (b) => createHash("sha256").update(b).digest("hex");

/** The program, its WebView2 listening for DevTools on `port`; `more`: its command line after `--data DIR`. */
function startProgram(more = []) {
  return startWebView(exe, ["--data", data, ...more], { port, env: { NGFXE_CACHE: cache } });
}

/** The page's DevTools session (the program's one window): `eval`, a mouse `click`, the tier's `host`; its exceptions
 *  and console errors into the log. */
function attach() {
  return attachPage(port, origin, {
    ms: timeoutMs,
    what: "the studio's page",
    pageDomain: false,
    onError: (kind, text) => log.push(`${kind} ${text}`),
  });
}

/** What answers on the DevTools `port` now: the browser's socket and the process listening there; `null` when nothing
 *  does. */
async function devtools() {
  try {
    const r = await fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1000) });
    if (!r.ok) return null;
    const { webSocketDebuggerUrl: url } = await r.json();
    return { url, pid: listener() };
  } catch {
    return null;
  }
}

/** The process listening on the DevTools `port` (netstat's owner of the socket), or `null`. */
function listener() {
  const r = spawnSync("netstat", ["-ano", "-p", "TCP"], { encoding: "utf8", windowsHide: true });
  for (const l of (r.stdout ?? "").split(/\r?\n/)) {
    const w = l.trim().split(/\s+/);
    if (w[0] === "TCP" && w[1]?.endsWith(`:${port}`) && w[3] === "LISTENING") return Number(w[4]);
  }
  return null;
}

/** After a Quit: the first program's browser gone from the DevTools port, nothing answering there for a second; the
 *  milliseconds it took. Over 10 s is the program's fault: its browser outlived it. */
async function browserGone(old) {
  const t0 = Date.now();
  let quietSince = null;
  for (;;) {
    const now = await devtools();
    if (now !== null) quietSince = null;
    else quietSince ??= Date.now();
    if (quietSince !== null && Date.now() - quietSince >= 1000) return quietSince - t0;
    if (Date.now() - t0 > 10000) {
      throw new Error(
        `the first program's browser outlived its host for over 10 s after File › Quit (pid ${String(old?.pid)}, ` +
          `${String(old?.url)}): the program's quit leaves its web view running`,
      );
    }
    await sleep(100);
  }
}

/** Whether the browser answering `now` is another than `old`: another socket, and another process where both are
 *  known. */
const another = (now, old) =>
  now !== null && now.url !== old?.url && (now.pid === null || old?.pid == null || now.pid !== old.pid);

/** The second program's page, attached only once its browser is another than `old`, and checked again after. */
async function attachAnother(old) {
  const t0 = Date.now();
  for (;;) {
    const now = await devtools();
    if (another(now, old)) break;
    if (Date.now() - t0 > timeoutMs) {
      throw new Error(`no other browser than the first answered: ${JSON.stringify({ old, now })}`);
    }
    await sleep(100);
  }
  const p = await attach();
  const now = await devtools();
  if (!another(now, old))
    throw new Error(`the page attached is not the second program's: ${JSON.stringify({ old, now })}`);
  return p;
}

/** The program ended by File › Quit: whether its web view still answered the click. It may be gone before it does, so its
 *  exit code alone says that it quit: a program that fell over at Quit ends with another. */
async function quit(d, program) {
  const answered = await d.menu("File", "Quit").then(
    () => true,
    (e) => {
      if (!/^Input\.dispatchMouseEvent: .*DevTools connection closed$/.test(e.message)) throw e;
      return false;
    },
  );
  const code = await Promise.race([program.exited, sleep(timeoutMs).then(() => "still running")]);
  if (code !== 0) throw new Error(`Quit: the program ended with ${String(code)}; ${program.tail()}`);
  return answered;
}

async function main() {
  if (!exe || !data || !die || !installer || !phone || !picture || !cache || !out || !repo) {
    throw new Error(
      "usage: studio-desktop-e2e.mjs --exe PATH --data DIR --die FILE --installer FILE --phone FILE --picture FILE " +
        "--cache DIR --out DIR --repo DIR",
    );
  }
  const step = (name, extra = {}) => steps.push({ step: name, ok: true, ...extra });
  const want = readFileSync(die);
  const t0 = Date.now();
  let program = startProgram([`${installer}#!/@overlay!/Disk1/@is/mcu.bin`]);
  let p = null;
  try {
    p = await attach();
    let d = studioDriver(p, timeoutMs);
    const ready = await d.when((s) => s.ready && s.engine, "the core and its engine ready");
    const caps = ["host_dialogs", "host_paths", "saves", "recent", "die_cache", "quit"];
    const missing = caps.filter((c) => !ready.capabilities.includes(c));
    if (missing.length > 0) throw new Error(`the native host lacks ${missing.join(", ")}`);
    const linked = await d.when((s) => s.selection?.path.endsWith("!/@overlay!/Disk1/@is/mcu.bin"), "the deep link");
    step("start", {
      ms: Date.now() - t0,
      browser: p.product,
      url: p.url,
      host: linked.status?.backend ?? null,
      selected: linked.selection.path.split("!").slice(1).join("!"),
    });

    // the window as a program's own
    const win = await windowChecks(p, { program: "Firmware studio", size: [1400, 900], least: [640, 560] });
    if (!win.ok) throw new Error(`the window: ${JSON.stringify(win)}`);
    step("window", win);

    // Open… answered by the script: the die's regions
    await p.host({ answer: [[die]] });
    await d.button("Open…");
    await d.when(
      (s) => ["synthetic.nor", "MCU", "hole", "PPM window", "PMM category 0"].every((l) => s.rows.includes(l)),
      "the die's regions",
    );
    const asked = (await p.host({})).asked;
    if (!asked.some((a) => a.title === "Open a firmware file")) {
      throw new Error(`the open dialog was not asked: ${JSON.stringify(asked)}`);
    }
    step("open", { asked: asked.map((a) => a.title) });

    // a copy of the die dropped on the window by its path
    const copy = join(out, "dropped.nor");
    copyFileSync(die, copy);
    await p.host({ drop: [copy] });
    await d.when((s) => s.rows.includes("dropped.nor"), "the dropped die");
    step("drop");

    // File › Dies
    await d.menu("File", "Dies", "synth (r1)");
    const listed = await d.when((s) => s.rows.includes("final.nor"), "the cache's die opened");
    step("cache", { cached: listed.cached.map((c) => c.build) });

    // the die exported through the save dialog: its own bytes; one answered inside the work tree refused
    await d.row("synthetic.nor");
    const to = join(out, "export.nor");
    await p.host({ answer: [[to]] });
    await d.button("Export…");
    const done = await d.when(
      (s) => s.jobs.some((j) => j.state.kind === "done" && j.state.text.includes("export.nor")),
      "the export written",
    );
    const got = readFileSync(to);
    if (sha(got) !== sha(want)) throw new Error(`the export's ${got.length} B are not the die's`);
    const offered = (await p.host({})).asked.find((a) => a.title === "Export")?.offered ?? null;
    const inside = join(repo, "studio-export-refused.nor");
    await p.host({ answer: [[inside]] });
    await d.button("Export…");
    const refused = await d.when(
      (s) => s.jobs.some((j) => j.state.kind === "failed" && j.state.why.includes("git work tree")),
      "the export inside the work tree refused",
    );
    if (existsSync(inside)) throw new Error(`${inside} was written`);
    step("export", {
      bytes: statSync(to).size,
      offered,
      wrote: done.jobs.find((j) => j.state.kind === "done")?.state.text ?? null,
      refused: refused.jobs.find((j) => j.state.kind === "failed")?.state.why ?? null,
    });

    // a phone's files: the dialogs answered with a file in the scratch folder
    const files = await phoneSteps(p, d, {
      phone,
      picture,
      die: "synthetic.nor",
      timeoutMs,
      open: async (f) => {
        await p.host({ answer: [[f]] });
        await d.button("Open…");
      },
      saved: async (suffix, press) => {
        const at = join(out, `saved ${suffix}`);
        await p.host({ answer: [[at]] });
        await press();
        await d.when((s) => s.jobs.some((j) => j.state.kind === "done" && j.state.text.includes(basename(at))), at);
        return readFileSync(at);
      },
    });
    step("phone", files);

    // File › Quit, the browser answering now the first program's
    const first = await devtools();
    const answered = await quit(d, program);
    // its page let go: its web view's hang watch ended (a capture under way finished)
    await p.close();
    const goneMs = await browserGone(first);
    step("quit", { click_answered: answered, exit: 0, browser_gone_ms: goneMs, browser_pid: first?.pid ?? null });

    // a second program over the same --data: the recent list kept
    program = startProgram();
    p = await attachAnother(first);
    d = studioDriver(p, timeoutMs);
    const again = await d.when((s) => s.ready && s.recent.length > 0, "the recent list");
    if (!again.recent.includes(die)) throw new Error(`the recent list lacks the die: ${JSON.stringify(again.recent)}`);
    await d.menu("File", "Open recent", die);
    await d.when((s) => s.rows.includes(basename(die)) && s.rows.includes("MCU"), "the recent die opened");
    step("recent", { recent: again.recent.map((r) => basename(r)) });
    await quit(d, program);
    const errors = log.filter((l) => l.startsWith("exception"));
    if (errors.length > 0) throw new Error(`exceptions on the page: ${errors.join("; ")}`);
    return { ok: true, steps, log: log.slice(-20) };
  } finally {
    // the page let go before its program goes: a hang's capture under way finished while the stall may still be on
    await p?.close();
    program.proc.kill();
  }
}

main()
  .then((r) => {
    console.log(JSON.stringify(r));
    process.exit(0);
  })
  .catch((e) => {
    console.log(JSON.stringify({ ok: false, error: String(e?.message ?? e), steps, log: log.slice(-40) }));
    process.exit(1);
  });
