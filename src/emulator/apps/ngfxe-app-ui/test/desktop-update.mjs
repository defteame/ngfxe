// SPDX-License-Identifier: MPL-2.0
// The desktop programs' own updates end to end (`docs/architecture/apps.md#the-desktop-app`). A portable copy of a
// program (the emulator's desktop app or the firmware studio) is unzipped into a scratch folder with the person's data
// in it (`data\` beside the program) and started as a person starts it, against a fake GitHub on the loopback
// (`NGFXE_UPDATE_API`). The fake answers the newest release and the program's own, serves the newer zip slowly enough
// for its progress to show, and signs the update manifest with the run's own key, given to the program by
// `NGFXE_UPDATE_KEY` in place of the built-in keys. The program is driven over WebView2's DevTools as the desktop smoke
// is (../../../../../tools/browser/cdp.mjs): the notice, *Update*, the download's progress, *Restart now*; it restarts
// by itself at the new version, its notice saying so. Then the folder: the new program's files in place, the renamed
// old ones gone, the person's data and the portable marker unchanged, the requests anonymous, the new program without
// the web's mark (so no SmartScreen prompt). Last, the Settings menu's *Update check* (on, its line) in both themes. A
// screenshot of each step; one JSON line of findings; exit 0 when every check held.
//
//   node test/desktop-update.mjs --program app|studio --old ZIP --old-version V --new ZIP --new-version V
//        --work DIR [--shots DIR] [--port P] [--rate BYTES_PER_S]
//
// `--work DIR` is emptied first. `--port` is WebView2's DevTools port (the relaunched program inherits it). The fake
// GitHub binds an ephemeral port on 127.0.0.1; if it does not start, the run stops.
import { spawnSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join, relative } from "node:path";

import { attachPage, sleep, startWebView, until } from "../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : dflt;
};
const program = opt("program", "app");
const oldZip = opt("old", null);
const newZip = opt("new", null);
const oldVersion = opt("old-version", null);
const newVersion = opt("new-version", null);
const work = opt("work", null);
const shots = opt("shots", null);
const port = Number(opt("port", "9471"));
const rate = Number(opt("rate", String(4 * 1024 * 1024)));
if (!oldZip || !newZip || !oldVersion || !newVersion || !work || !["app", "studio"].includes(program)) {
  console.error(
    "usage: node test/desktop-update.mjs --program app|studio --old ZIP --old-version V --new ZIP --new-version V " +
      "--work DIR [--shots DIR] [--port P] [--rate BYTES_PER_S]",
  );
  process.exit(2);
}

const PROGRAMS = {
  app: { exe: "ngfxe-desktop.exe", asset: "ngfxe-windows-x64-portable.zip", name: "ngfxe" },
  studio: {
    exe: "ngfxe-fw-studio.exe",
    asset: "ngfxe-fw-studio-windows-x64-portable.zip",
    name: "The firmware studio",
  },
};
const P = PROGRAMS[program];
const origin = "http://tauri.localhost";
const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const findings = { program, from: oldVersion, to: newVersion, checks: {}, shots: [], requests: [] };
let failed = 0;
const check = (name, ok, detail = undefined) => {
  findings.checks[name] = detail === undefined ? ok : { ok, detail };
  if (!ok) {
    failed++;
    console.error(`desktop-update: FAILED ${name}${detail === undefined ? "" : `: ${JSON.stringify(detail)}`}`);
  }
};

/** Every file under `dir` (relative, `/`-separated) but those under `skip`'s folders. */
function files(dir, skip = []) {
  const out = [];
  const walk = (d) => {
    for (const n of readdirSync(d)) {
      const p = join(d, n);
      const r = relative(dir, p).split("\\").join("/");
      if (skip.some((s) => r === s || r.startsWith(`${s}/`))) continue;
      if (statSync(p).isDirectory()) walk(p);
      else out.push(r);
    }
  };
  walk(dir);
  return out.sort();
}

/** Windows' own tar (bsdtar, which reads a zip; another `tar` on the path may not). */
const TAR = join(process.env.SystemRoot ?? "C:/Windows", "System32", "tar.exe");

/** `zip` unzipped into `into` (Windows' own tar); the one folder it holds, or `into` itself. */
function unzip(zip, into) {
  mkdirSync(into, { recursive: true });
  const r = spawnSync(TAR, ["-xf", zip, "-C", into], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`tar -xf ${zip}: ${r.stderr}`);
  const top = readdirSync(into);
  return top.length === 1 && statSync(join(into, top[0])).isDirectory() ? join(into, top[0]) : into;
}

/** A PowerShell command's output. */
function ps(command) {
  const r = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", command], { encoding: "utf8" });
  return (r.stdout ?? "").trim();
}

// ---- the folders: the old copy unzipped, the person's data in it; the new zip unzipped apart, for the comparison
rmSync(work, { recursive: true, force: true });
const dir = unzip(oldZip, join(work, "copy"));
const expected = unzip(newZip, join(work, "expected"));
const exe = join(dir, P.exe);
const data = join(dir, "data");
mkdirSync(join(data, "person"), { recursive: true });
const keep = "the person's own file: never touched by an update\n";
writeFileSync(join(data, "person", "keep.txt"), keep);
const marker = "data = beside\n# the person's choice, as they left it\n";
writeFileSync(join(dir, "portable.txt"), marker);
if (shots) mkdirSync(shots, { recursive: true });

// ---- the fake GitHub
const newBytes = readFileSync(newZip);
const oldBytes = readFileSync(oldZip);
// the run's signing key (Ed25519 from a fixed seed, as a PKCS#8 document) and its public key's 32 bytes
const signer = createPrivateKey({
  key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, 9)]),
  format: "der",
  type: "pkcs8",
});
const signerKey = createPublicKey(signer).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
// the newer release's update manifest (`ngfxe.update/1`) and its signature (`ngfxe.sig/1`)
const manifest = Buffer.from(
  `${JSON.stringify(
    {
      schema: "ngfxe.update/1",
      version: newVersion,
      files: [{ name: P.asset, size: newBytes.length, sha256: sha256(newBytes) }],
    },
    null,
    2,
  )}\n`,
);
const manifestSig = Buffer.from(
  `${JSON.stringify(
    { schema: "ngfxe.sig/1", key: signerKey, signature: sign(null, manifest, signer).toString("hex") },
    null,
    2,
  )}\n`,
);
const release = (tag, bytes, base) => ({
  tag_name: tag,
  name: `ngfxe ${tag.slice(1)}`,
  html_url: `${base}/releases/tag/${tag}`,
  draft: false,
  prerelease: false,
  assets: [
    {
      name: P.asset,
      state: "uploaded",
      size: bytes.length,
      digest: `sha256:${sha256(bytes)}`,
      browser_download_url: `${base}/download/${tag}/${P.asset}`,
    },
    ...["ngfxe-update.json", "ngfxe-update.json.sig"].map((name) => ({
      name,
      state: "uploaded",
      size: 1,
      browser_download_url: `${base}/download/${tag}/${name}`,
    })),
  ],
});
const server = createServer((req, res) => {
  findings.requests.push({
    path: req.url,
    ua: req.headers["user-agent"] ?? null,
    identity: ["authorization", "cookie", "from"].filter((h) => h in req.headers),
  });
  const base = `http://127.0.0.1:${server.address().port}`;
  const json = (v) => {
    const b = Buffer.from(JSON.stringify(v));
    res.writeHead(200, { "content-type": "application/json", "content-length": b.length });
    res.end(b);
  };
  if (req.url === "/repos/defteame/ngfxe/releases/latest") return json(release(`v${newVersion}`, newBytes, base));
  if (req.url === `/repos/defteame/ngfxe/releases/tags/v${oldVersion}`)
    return json(release(`v${oldVersion}`, oldBytes, base));
  for (const [name, body] of [
    ["ngfxe-update.json", manifest],
    ["ngfxe-update.json.sig", manifestSig],
  ]) {
    if (req.url === `/download/v${newVersion}/${name}`) {
      res.writeHead(200, { "content-type": "application/octet-stream", "content-length": body.length });
      return res.end(body);
    }
  }
  if (req.url === `/download/v${newVersion}/${P.asset}`) {
    res.writeHead(200, { "content-type": "application/zip", "content-length": newBytes.length });
    // slowly enough for the progress to show: `rate` bytes a second, in 64 KiB pieces
    let at = 0;
    const piece = 64 * 1024;
    const next = () => {
      if (at >= newBytes.length || res.destroyed) return res.end();
      res.write(newBytes.subarray(at, at + piece));
      at += piece;
      setTimeout(next, (piece * 1000) / rate);
    };
    return next();
  }
  res.writeHead(404, { "content-type": "application/json" });
  res.end('{"message":"Not Found"}');
});
await new Promise((ok, fail) => {
  server.once("error", fail);
  server.listen(0, "127.0.0.1", ok);
}).catch((e) => {
  console.error(`desktop-update: the fake GitHub did not start: ${e.message}`);
  process.exit(1);
});
const api = `http://127.0.0.1:${server.address().port}`;
findings.api = api;
findings.devtools = port;

/** The notice's state in the page: its kind and title, or null. */
const notice = (p) =>
  p.eval(`(() => {
    const n = document.querySelector("[data-update]");
    return n ? { kind: n.getAttribute("data-update"), title: n.querySelector("[data-update-title]")?.textContent ?? "",
      text: n.textContent } : null;
  })()`);
const press = (p, action) =>
  p.eval(
    `(() => { const b = document.querySelector('[data-update-action="${action}"]'); if (b) b.click(); return !!b; })()`,
  );
/** The centre of what `js` (an expression) finds, once there, scrolled into view as a person scrolls a long menu. */
const centre = (p, js) =>
  p.eval(`(() => {
    const e = ${js};
    if (!e) return null;
    e.scrollIntoView({ block: "nearest" });
    const b = e.getBoundingClientRect();
    return b.width > 0 ? { x: b.left + b.width / 2, y: b.top + b.height / 2 } : null;
  })()`);
/** A click as a person's pointer makes it (the menus open on the pointer's press). */
async function clickAt(p, js, what) {
  const c = await until(() => centre(p, js), 15000, what);
  await p.click(c.x, c.y);
}
const SETTINGS_BUTTON = `document.querySelector('button[aria-label="Settings"]')`;
const item = (role, name) =>
  `[...document.querySelectorAll('[role="${role}"]')].find((e) => e.textContent.trim() === ${JSON.stringify(name)})`;
/** Closes the open menu (Escape, as a person does) and waits until it is gone; the focus it returns to its button is
 *  let go, so no tooltip covers the shots. */
const escape = async (p) => {
  for (let i = 0; i < 4; i++) {
    if (!(await p.eval(`!!document.querySelector('[role="menu"]')`))) {
      await p.eval(`document.activeElement?.blur()`);
      return;
    }
    await p.key({ key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 }, true);
    await p.key({ key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 }, false);
    await sleep(400);
  }
};
/** The theme chosen in the Settings menu (the menu closes with the choice). */
async function theme(p, name) {
  await escape(p);
  await clickAt(p, SETTINGS_BUTTON, "the Settings button");
  await clickAt(p, item("menuitemradio", name), `the theme ${name}`);
  // the pointer away from the button: no tooltip over the shots
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 4, y: 300 });
  await sleep(500);
}

async function shot(p, name) {
  if (!shots) return;
  const { data: b64 } = await p.send("Page.captureScreenshot", { format: "png" });
  const file = join(shots, `${program}-${name}.png`);
  writeFileSync(file, Buffer.from(b64, "base64"));
  findings.shots.push(file);
}

// ---- the old program: the notice, Update, the progress, Restart now
// as a person starts it: no command line, its data beside it (the marker's), the web view's profile there too
const shell = startWebView(exe, [], { port, env: { NGFXE_UPDATE_API: api, NGFXE_UPDATE_KEY: signerKey } });
// however the run ends, nothing of ours is left running: the shell, and the program it started again
let shellRuns = true;
void shell.exited.then(() => (shellRuns = false));
let relaunched = null;
process.on("exit", () => {
  if (shellRuns) spawnSync("taskkill", ["/PID", String(shell.proc.pid), "/T", "/F"]);
  if (relaunched) spawnSync("taskkill", ["/PID", relaunched, "/T", "/F"]);
});
let p = await attachPage(port, origin, { ms: 60000 });
const seen = await until(
  async () => {
    const n = await notice(p);
    return n?.kind === "available" ? n : null;
  },
  60000,
  "the update's notice",
);
check("notice", seen.title === `${P.name} ${newVersion} is available`, seen.title);
await sleep(400);
await shot(p, "1-notice");
check("update pressed", await press(p, "download"));
const progress = await until(
  async () => {
    const v = await p.eval(
      `(() => { const b = document.querySelector('[role="progressbar"]'); return b ? Number(b.getAttribute("aria-valuenow")) : 0; })()`,
    );
    return v > newBytes.length / 4 ? v : null;
  },
  60000,
  "the download's progress",
);
check("progress shown", progress > 0, progress);
await shot(p, "2-progress");
const ready = await until(
  async () => {
    const n = await notice(p);
    return n?.kind === "ready" || n?.kind === "failed" ? n : null;
  },
  120000,
  "the update ready",
);
check("ready", ready.kind === "ready", ready.text);
await sleep(300);
await shot(p, "3-ready");
check("restart pressed", await press(p, "restart"));
const code = await Promise.race([shell.exited, sleep(60000).then(() => "timeout")]);
check("old program ended", code !== "timeout", code);
// its page let go: its web view's hang watch ended (a capture under way finished)
await p.close();

// ---- the program started again by itself: the new version, its notice once, the folder (the old program's web view
// may answer on the port a moment longer: attached again until the new one's page is there)
let after = null;
let last = null;
for (let i = 0; i < 6 && after === null; i++) {
  await sleep(1500);
  let q = null;
  try {
    q = await attachPage(port, origin, { ms: 90000, what: "the updated program's page" });
    after = await until(
      async () => {
        const n = await notice(q);
        return n?.kind === "updated" ? n : null;
      },
      30000,
      "the updated notice",
    );
    p = q;
  } catch (e) {
    last = e;
    // an attempt's page let go (the old program's web view, answering a moment longer)
    await q?.close();
  }
}
if (after === null) throw last ?? new Error("the updated program's page never came");
check("updated notice", after.title === `${P.name} was updated to ${newVersion}`, after.title);
await sleep(400);
await shot(p, "4-restarted");
const pid = ps(
  `(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq '${exe.replace(/'/g, "''")}' } | Select-Object -First 1).ProcessId`,
);
findings.relaunched_pid = pid;
if (/^\d+$/.test(pid)) relaunched = pid;
check("relaunched program runs from the copy", /^\d+$/.test(pid), pid);
// the files: every one of the new zip's as it has it (the marker the person's), no renamed one left
await sleep(2000);
const want = files(expected);
const differ = want.filter(
  (r) => r !== "portable.txt" && sha256(readFileSync(join(dir, r))) !== sha256(readFileSync(join(expected, r))),
);
check("new files in place", differ.length === 0, differ.slice(0, 5));
check("program is the new one", sha256(readFileSync(exe)) === sha256(readFileSync(join(expected, P.exe))));
const olds = files(dir, ["data"]).filter((r) => r.endsWith(".old"));
check("old files swept", olds.length === 0, olds);
check("staging gone", !existsSync(join(dir, ".update", P.exe.replace(/\.exe$/, ""))));
check("person's data kept", readFileSync(join(data, "person", "keep.txt"), "utf8") === keep);
check("marker kept", readFileSync(join(dir, "portable.txt"), "utf8") === marker);
const streams = ps(`(Get-Item -LiteralPath '${exe.replace(/'/g, "''")}' -Stream * | ForEach-Object Stream) -join ','`);
check("no mark of the web on the new program", !streams.includes("Zone.Identifier"), streams);
check(
  "requests anonymous",
  findings.requests.every(
    (r) => [`ngfxe/${oldVersion}`, `ngfxe/${newVersion}`].includes(r.ua) && r.identity.length === 0,
  ),
  findings.requests.map((r) => `${r.path} ${r.ua}`),
);
// the notice said once: OK, and it is gone
await press(p, "seen");
await sleep(500);
check("updated notice dismissed", (await notice(p)) === null);
// the setting, in the Settings menu: the update check on, its one line
await clickAt(p, SETTINGS_BUTTON, "the Settings button");
const setting = await until(
  () =>
    p.eval(`(() => {
      const c = document.querySelector('[data-setting="updates"]');
      const n = document.querySelector('[data-note="updates"]');
      return c && n ? { checked: c.getAttribute("aria-checked"), note: n.textContent } : null;
    })()`),
  15000,
  "the update setting",
).catch(() => null);
check("setting shown, on", setting?.checked === "true", setting);
await sleep(300);
await shot(p, "5-setting-dark");
await escape(p);
await theme(p, "Light");
await clickAt(p, SETTINGS_BUTTON, "the Settings button");
await sleep(400);
await shot(p, "5-setting-light");
await escape(p);
await theme(p, "Dark");

// ---- the end: the updated program closed (ours, by its PID), the server
if (/^\d+$/.test(pid)) {
  spawnSync("taskkill", ["/PID", pid]);
  await sleep(3000);
  spawnSync("taskkill", ["/PID", pid, "/T", "/F"]);
  relaunched = null;
}
server.close();
await p.close();
console.log(JSON.stringify({ ...findings, failed }));
process.exit(failed === 0 ? 0 : 1);
