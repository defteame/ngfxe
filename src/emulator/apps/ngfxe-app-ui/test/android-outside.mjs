// SPDX-License-Identifier: MPL-2.0
// What the Android app does with an address outside it (`docs/architecture/apps.md#the-android-app`): every way a page
// has to leave is tried in the app on a device, over each of its cores. The app's web view keeps the app's page, a link
// opens in the person's browser, and nothing else is handed to another app. Google's Safe Browsing is off in the app
// because of this, so a way out found here is a fault however small it looks.
//
// The app is a debug build (`cargo xtask android build --debug`), installed, with a Nokia made in it. The addresses are under `.invalid`, which no
// server ever has: a page that left shows an error of the web view's, and nothing goes out.
//
//   node test/android-outside.mjs --on SERIAL [--adb PATH] [--port P] [--cores native,web] [--registry MODEL:IMAGE]
//
// `--registry MODEL:IMAGE` (`RM-37:rm37-0440-r3-m34`, a model and one of its flash images in ngfxe's registry; it goes
// over the internet): over the page's own core the shell asks the registry for the page. The image is fetched twice,
// the first time with one bit of it turned over on its way to the page, which must refuse it, then as it is.
//
// One line a way out, then a summary; exit 0 when all held.
import { spawnSync } from "node:child_process";

import { attachPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { askImage, getImage, powerOn, stop, toModel } from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : dflt;
};
const serial = opt("on", null);
if (!serial) {
  console.error(
    "usage: node test/android-outside.mjs --on SERIAL [--adb PATH] [--port P] [--cores native,web] [--registry M:ID]",
  );
  process.exit(2);
}
const adbPath = opt("adb", "adb");
const port = Number(opt("port", "9337"));
const cores = opt("cores", "native,web").split(",");
const APP = "com.ngfxe.dev";
const ORIGIN = "https://in-app.ngfxe.com";
const OUT = "https://outside.invalid";

function adb(...words) {
  const r = spawnSync(adbPath, ["-s", serial, ...words], { encoding: "utf8" });
  if (r.status !== 0 && words[0] !== "shell") throw new Error(`adb ${words.join(" ")}: ${r.stderr || r.stdout}`);
  return r.stdout.replaceAll("\r", "");
}

/** The app started (or brought back) over `core`, its page's DevTools on `port`. */
async function started(core) {
  const web = core === "web" ? "true" : "false";
  adb("shell", `am start -W -n ${APP}/com.ngfxe.MainActivity --ez silent true --ez web ${web}`);
  await until(
    () => {
      const pid = adb("shell", `pidof ${APP}`).trim();
      const socket = `webview_devtools_remote_${pid}`;
      if (pid === "" || !adb("shell", "cat /proc/net/unix").includes(socket)) return null;
      adb("forward", `tcp:${port}`, `localabstract:${socket}`);
      return true;
    },
    60_000,
    "the app's web view",
  );
}

/** What was opened outside the app since `from` (a line count of the system's log): the addresses. */
function opened() {
  return [...adb("logcat", "-d", "-s", "ActivityTaskManager:I").matchAll(/START u0 \{(.*?)\}/g)]
    .map((m) => /act=android\.intent\.action\.VIEW\b.*?\bdat=(\S+)/.exec(m[1])?.[1])
    .filter((dat) => dat !== undefined);
}

const link = (href, more = "") =>
  `(() => { const a = document.createElement("a"); a.href = ${JSON.stringify(href)}; ${more} document.body.append(a); a.click(); a.remove(); })()`;
const form = (method, target = "") =>
  `(() => { const f = document.createElement("form"); f.method = "${method}"; f.action = "${OUT}/form"; f.target = "${target}"; const i = document.createElement("input"); i.name = "a"; i.value = "1"; f.append(i); document.body.append(f); f.submit(); f.remove(); })()`;

const UNDER_A_FINGER = `(() => { const a = document.createElement("a"); a.id = "under-a-finger"; a.href = "${OUT}/touched"; a.target = "_blank"; a.rel = "noreferrer"; a.style = "position:fixed;left:50px;top:100px;width:200px;height:100px;z-index:99999"; document.body.append(a); })()`;

/** Each way: its name, what the page runs, whether the person's browser is to open. */
const WAYS = [
  ["a link", link(`${OUT}/link`), true],
  ["a link for a new window", link(`${OUT}/blank`, 'a.target = "_blank"; a.rel = "noreferrer";'), true],
  ["a link over HTTP", link("http://outside.invalid/plain"), true],
  ["window.open", `void window.open("${OUT}/open", "_blank", "noopener,noreferrer")`, true],
  ["location.assign", `location.assign("${OUT}/assign")`, true],
  ["location.replace", `location.replace("${OUT}/replace")`, true],
  // the web view hands it on as it does a link, before the page's own rule on forms is asked
  ["a form's GET", form("get"), true],
  ["a form's POST", form("post"), false],
  ["a form's POST for a new window", form("post", "_blank"), false],
  ["an address like the app's own", link(`${ORIGIN}.outside.invalid/app/`), true],
  ["another scheme", link("intent://outside#Intent;scheme=ngfxe-test;end"), false],
  ["a file of the device's", link("file:///sdcard/a.html"), false],
  ["another app's content", link("content://outside.invalid/a"), false],
  ["window.open of nothing", `void window.open("about:blank", "_blank")`, false],
];

/** The page's ways of getting at something outside without leaving: each must fail. */
const REACHES = {
  "a frame": `new Promise((ok) => { document.addEventListener("securitypolicyviolation", (e) => ok(e.effectiveDirective), { once: true }); const f = document.createElement("iframe"); f.src = "${OUT}/frame"; document.body.append(f); setTimeout(() => ok("nothing stopped it"), 4000); setTimeout(() => f.remove(), 4500); })`,
  "a fetch": `fetch("${OUT}/fetch").then(() => "answered", () => "refused")`,
};

/** In the page's workers: a gzip member of the registry's comes with one bit turned over, until `__asIs` is set. */
const TURN_A_BIT = `(() => {
  const real = self.fetch;
  self.fetch = async (url, init) => {
    const r = await real(url, init);
    if (self.__asIs || !String(url).endsWith(".gz") || !r.ok) return r;
    const bytes = new Uint8Array(await r.arrayBuffer());
    bytes[bytes.length >> 1] ^= 0x20;
    self.__turned = (self.__turned ?? 0) + 1;
    return new Response(bytes, { status: r.status, headers: r.headers });
  };
})()`;

let failed = 0;
function row(core, name, ok, said) {
  if (!ok) failed += 1;
  console.log(`${ok ? "ok    " : "FAILED"}  ${core}: ${name}: ${said}`);
}

for (const core of cores) {
  adb("shell", `am force-stop ${APP}`);
  await started(core);
  let p = await attachPage(port, ORIGIN);
  await until(async () => ((await p.state())?.phase === "ready" ? true : null), 180_000, "the page");
  const mark = `stays-${String(Date.now())}`;
  await p.eval(`window.__stays = "${mark}"`);
  const stays = async () => (await p.eval("JSON.stringify([window.__stays, location.href])").catch(() => null)) ?? "";
  const home = JSON.stringify([mark, `${ORIGIN}/app/`]);

  /** After a way out was tried: the same page is there, and `browser` says whether the person's browser was opened. */
  const held = async (name, browser) => {
    const gone = await until(() => (opened().length > 0 ? true : null), browser ? 8000 : 2500, "x").catch(() => false);
    await sleep(500);
    const out = opened();
    // back to the app, whose page has stood still meanwhile
    if (gone) await started(core);
    const here = await stays();
    const right = browser ? out.length === 1 && out[0].includes("outside.invalid") : out.length === 0;
    row(
      core,
      name,
      here.startsWith(home.slice(0, -2)) && right,
      `page ${here}, opened outside: ${out.join(" ") || "nothing"}`,
    );
    adb("logcat", "-c");
    if (!here.includes(mark)) {
      // the page was lost: the next way starts from a new one
      adb("shell", `am force-stop ${APP}`);
      await started(core);
      await p.close();
      p = await attachPage(port, ORIGIN);
      await until(async () => ((await p.state())?.phase === "ready" ? true : null), 180_000, "the page");
      await p.eval(`window.__stays = "${mark}"`);
      adb("logcat", "-c");
    }
  };

  adb("logcat", "-c");
  // a link under a finger while a Nokia runs: the page would ask before it is left, and here it is not left
  const running = (await p.state()).phone.open || (await p.state()).phones.some((x) => x.why === null);
  if (running) {
    if (!(await p.state()).phone.open) await powerOn(p);
    await p.eval(UNDER_A_FINGER);
    for (const [type, touchPoints] of [
      ["touchStart", [{ x: 100, y: 150, id: 0 }]],
      ["touchEnd", []],
    ]) {
      await p.send("Input.dispatchTouchEvent", { type, touchPoints });
    }
    await held("a link touched while a Nokia runs", true);
    await p.eval(`document.getElementById("under-a-finger")?.remove()`);
  } else {
    row(core, "a link touched while a Nokia runs", false, "no Nokia is kept in the app: make one first");
  }
  for (const [name, code, browser] of WAYS) {
    await p.send("Runtime.evaluate", { expression: code, userGesture: true });
    await held(name, browser);
  }
  // what no page can do and a fault of the shell's could: the web view itself told to load an address
  await p.send("Page.navigate", { url: `${OUT}/navigate` }).catch(() => null);
  await held("the web view told to load it", false);
  for (const [name, code] of Object.entries(REACHES)) {
    const said = await p.eval(code);
    row(core, name, said === (name === "a frame" ? "frame-src" : "refused"), String(said));
  }
  await held("the page after them", false);
  const [model, image] = core === "web" ? (opt("registry", null)?.split(":") ?? []) : [];
  if (image) {
    if ((await p.state()).phone.open) await stop(p); // Home's gallery is a page away from a running Nokia
    const workers = [];
    p.cdp.on((m) => {
      if (m.method === "Target.attachedToTarget") workers.push(m.params.sessionId);
    });
    await p.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
    await sleep(500);
    const inWorkers = (expression) =>
      Promise.all(workers.map((w) => p.cdp.send("Runtime.evaluate", { expression, returnByValue: true }, w)));
    await inWorkers(TURN_A_BIT);
    await toModel(p, model);
    const bad = await getImage(p, image);
    const turned = (await inWorkers("self.__turned ?? 0")).reduce((n, r) => n + r.result.value, 0);
    const why = bad.end.kind === "failed" ? bad.end.why : bad.end.kind;
    row(core, "a changed image of the registry's", turned > 0 && why.includes("SHA-256"), `${why} (${turned} changed)`);
    await inWorkers("self.__asIs = true");
    await askImage(p, image);
    // the failure stays its row's until the new download says something
    const good = await until(
      async () => ((await p.state()).images.transfers[image]?.kind === "done" ? "taken" : null),
      180_000,
      "the image as it is",
    ).catch((e) => String(e));
    row(core, "the same image as it is", good === "taken", good);
  }
  await p.close();
}
adb("shell", `am force-stop ${APP}`);
adb("forward", "--remove", `tcp:${port}`);
console.log(failed === 0 ? "android-outside: every way out held" : `android-outside: ${String(failed)} did not hold`);
process.exit(failed === 0 ? 0 : 1);
