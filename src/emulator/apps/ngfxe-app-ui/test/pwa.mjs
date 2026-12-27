// SPDX-License-Identifier: MPL-2.0
// The installable page in headless Chrome (tools/browser/cdp.mjs), the built app served at the root of its own origin
// as the hosted app is: the site's `_headers` applied as the static host does, its redirects (`/index.html` to `/`, a
// folder to its slash), each file's ETag and revalidation, and with `--gate NAME=CODE` the edge's access gate (every
// path but `/pass/` refused 403 without the code's cookie; each such request listed). Chrome reaches it at
// `https://app.ngfxe.test` (mapped to 127.0.0.1:PORT by its resolver rules; the run's own certificate, made with
// openssl by a throwaway CA under `--profiles` and named to Chrome by its key, since a service worker and the `Secure`
// cookie need a secure origin; nothing goes into a trust store), each test in a fresh profile. Each test prints one
// JSON line; exit 0 when all passed.
//
//   node test/pwa.mjs --site DIR [--port N] [--gate NAME=CODE] [--profiles DIR] [--shots DIR] TEST...
//
// DIR is a built app's folder as the deploy lays it (the build's `app/`, with `cargo xtask app render` laid over it for
// a gated test). The tests:
//   installable  visited (through `/pass/#CODE` where gated), its worker in control and its shell kept; Chrome's
//            `Page.getAppManifest` without errors and `Page.getInstallabilityErrors` empty; the manifest's type and the
//            worker's `Cache-Control` as served
//   offline  the server stopped after that visit: the page opens from the worker's copy and its core starts
//   update   a later build served (as a deploy brings one): *A new version is ready*, *Reload* brings it, only its
//            cache left
//   older    a browser that last opened an older build, whose worker answers the first visit after the deploy: the page
//            starts, and every file it gets is this build's but those that may be older (`KEPT_UNSUMMED`); then the
//            build's own worker in control and no older file left
//   banner   a phone's Chrome (390 × 844, touch, Android's user agent), a phone run before: the banner over Home with
//            the install question behind it; *Not now* dismisses it for good (`--shots`)
//   ios      iOS Safari's user agent at 390 × 844: the hint and the Share button's sign (`--shots`)
//   desktop  a computer's browser: no offer of the page's own, whatever the browser asks
//   start    (gated, the render's manifest) the installed app's start, `pass/?start`, with no cookie (an iOS
//            home-screen app's own jar): the form; the code typed, the app; started again, straight on
import { spawnSync } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:https";
import { tmpdir } from "node:os";
import { extname, join, relative, resolve, sep } from "node:path";

import { skinSums } from "../build/skins.ts";
import { KEPT_UNSUMMED, PAGE, unsummed } from "../src/model/pwa/build.ts";
import { launch, openPage } from "../../../../../tools/browser/cdp.mjs";
import { headersOf, readHeaders } from "../../../../../tools/browser/site-headers.mjs";

const args = process.argv.slice(2);
const opt = (name, fallback = null) => {
  const at = args.indexOf(name);
  if (at < 0) return fallback;
  const v = args[at + 1];
  args.splice(at, 2);
  return v;
};
const site = resolve(opt("--site") ?? "");
const port = Number(opt("--port", "8497"));
const gate = opt("--gate");
const profiles = resolve(opt("--profiles", join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "pwa-profiles")));
const shots = opt("--shots");
const tests = args;
if (!existsSync(join(site, "index.html")) || tests.length === 0) {
  console.error(
    "usage: node test/pwa.mjs --site DIR [--port N] [--gate NAME=CODE] [--profiles DIR] [--shots DIR] TEST...",
  );
  process.exit(2);
}
const [gateName, gateCode] = gate === null ? [null, null] : gate.split("=");
const ORIGIN = "https://app.ngfxe.test";

// ---- this run's certificate: a throwaway CA and its leaf for app.ngfxe.test ---------------------------------------

const tlsDir = join(profiles, "tls");
mkdirSync(tlsDir, { recursive: true });
function openssl(...a) {
  const r = spawnSync("openssl", a, { cwd: tlsDir, encoding: "utf8" });
  if (r.status !== 0) throw new Error(`openssl ${a.join(" ")}: ${r.stderr || r.error}`);
}
writeFileSync(join(tlsDir, "ca.cnf"), "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=ngfxe pwa check, throwaway\n");
writeFileSync(join(tlsDir, "leaf.cnf"), "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=app.ngfxe.test\n");
writeFileSync(
  join(tlsDir, "leaf.ext"),
  "subjectAltName=DNS:app.ngfxe.test\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n",
);
const ec = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"];
openssl("req", "-x509", ...ec, "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-config", "ca.cnf");
openssl("req", ...ec, "-keyout", "leaf.key", "-out", "leaf.csr", "-config", "leaf.cnf");
openssl(
  "x509",
  "-req",
  "-in",
  "leaf.csr",
  "-CA",
  "ca.pem",
  "-CAkey",
  "ca.key",
  "-CAcreateserial",
  "-out",
  "leaf.pem",
  "-days",
  "2",
  "-extfile",
  "leaf.ext",
);
const tls = { key: readFileSync(join(tlsDir, "leaf.key")), cert: readFileSync(join(tlsDir, "leaf.pem")) };
const spki = createHash("sha256")
  .update(new X509Certificate(tls.cert).publicKey.export({ type: "spki", format: "der" }))
  .digest("base64");

// ---- the static host ---------------------------------------------------------------------------------------------

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".opus": "audio/ogg",
};

/** The server: the folder `root(path)` names, the requests it saw. */
function host(root) {
  const seen = [];
  const sockets = new Set();
  const server = createServer(tls, (req, res) => {
    const url = new URL(req.url ?? "/", ORIGIN);
    const path = decodeURIComponent(url.pathname);
    const cookie = req.headers.cookie ?? "";
    const carried = gateName !== null && cookie.split(";").some((c) => c.trim() === `${gateName}=${gateCode}`);
    const answer = (status, headers, body) => {
      seen.push({
        path: url.pathname + url.search,
        status,
        cookie: carried,
        dest: req.headers["sec-fetch-dest"] ?? "",
        worker: req.headers["service-worker"] === "script",
        type: headers["Content-Type"] ?? "",
        cache: headers["Cache-Control"] ?? "",
      });
      res.writeHead(status, headers);
      res.end(req.method === "HEAD" ? undefined : body);
    };
    // the edge's gate: every path but the access link's page
    if (gateName !== null && !path.startsWith("/pass/") && !carried) {
      answer(403, { "Content-Type": "text/plain" }, "blocked by the access gate\n");
      return;
    }
    const dir = root(path);
    if (path.split("/").some((p) => p === ".." || p.startsWith(".")) || path.endsWith("/_headers")) {
      answer(404, {}, "not found\n");
      return;
    }
    // the static host's pages: `/x/index.html` sent to `/x/`, a folder to its slash, `/x/` its index
    if (path.endsWith("/index.html")) {
      answer(307, { Location: path.slice(0, -"index.html".length) + url.search }, "");
      return;
    }
    let file = resolve(dir, `.${path}`);
    if (!file.startsWith(dir + sep) && file !== dir) {
      answer(404, {}, "not found\n");
      return;
    }
    if (existsSync(file) && statSync(file).isDirectory()) {
      if (!path.endsWith("/")) {
        answer(307, { Location: `${path}/${url.search}` }, "");
        return;
      }
      file = join(file, "index.html");
    }
    if (!existsSync(file) || !statSync(file).isFile()) {
      answer(404, { "Content-Type": "text/plain" }, "not found\n");
      return;
    }
    const body = readFileSync(file);
    const etag = `"${createHash("sha1").update(body).digest("hex")}"`;
    const headers = {
      "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
      "Cache-Control": "public, max-age=0, must-revalidate",
      ETag: etag,
    };
    // the served folder's `_headers` over them, read on each answer (a later build brings its own); a folder without
    // one adds none
    const rulesFile = join(dir, "_headers");
    const rules = existsSync(rulesFile) ? readHeaders(readFileSync(rulesFile, "utf8")) : [];
    Object.assign(headers, headersOf(rules, path));
    if (req.headers["if-none-match"] === etag) answer(304, headers, "");
    else answer(200, headers, body);
  });
  server.on("connection", (s) => {
    sockets.add(s);
    s.on("close", () => sockets.delete(s));
  });
  return {
    seen,
    start: () =>
      new Promise((ok, fail) => {
        server.once("error", fail);
        server.listen(port, "127.0.0.1", () => {
          server.off("error", fail);
          ok();
        });
      }),
    stop: () =>
      new Promise((ok) => {
        server.close(() => ok());
        for (const s of sockets) s.destroy();
      }),
  };
}

// ---- the browser -------------------------------------------------------------------------------------------------

let profileCount = 0;
async function browser(name) {
  const dir = join(profiles, `${name}-${++profileCount}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  return launch({
    profile: dir,
    args: [
      `--host-resolver-rules=MAP app.ngfxe.test:443 127.0.0.1:${port}`,
      `--ignore-certificate-errors-spki-list=${spki}`,
      "--bypass-app-banner-engagement-checks",
      "--no-proxy-server",
    ],
  });
}

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

async function until(page, expression, ms = 60000, what = expression) {
  const end = Date.now() + ms;
  for (;;) {
    let v = null;
    try {
      v = await page.eval(expression);
    } catch {
      // the page between two documents
    }
    if (v) return v;
    if (Date.now() > end) throw new Error(`waited ${ms} ms for ${what}`);
    await sleep(200);
  }
}

const CONTROLLED = "navigator.serviceWorker.controller !== null";
const KEPT = `caches.keys().then(async (ks) => {
  const own = ks.filter((k) => k.startsWith("ngfxe-app-"));
  if (own.length !== 1) return null;
  const n = (await (await caches.open(own[0])).keys()).length;
  return { cache: own[0], files: n };
})`;
const READY = "window.__ngfxe ? window.__ngfxe.state().phase : null";

/** The page visited the way a person comes to it: through the access link where the site is gated. */
async function visit(cdp, path = "/") {
  const first = gateName === null ? `${ORIGIN}${path}` : `${ORIGIN}/pass/#${gateCode}`;
  const page = await openPage(cdp, first);
  if (gateName !== null) {
    try {
      await until(page, `location.pathname === "/" && document.readyState === "complete"`, 30000);
    } catch {
      // the access link's page says why it did not go on
      const said = await page.eval(`location.href + ": " + (document.getElementById("words")?.textContent ?? "")`);
      throw new Error(`the access link did not open the app: ${said}`);
    }
  }
  await until(page, `document.readyState === "complete"`);
  return page;
}

/** The build's description in a served `sw.js`: a string of JSON, the only one that begins with the version. */
const DESCRIBED = /"\{\\"version\\":(?:[^"\\]|\\.)*"/;

function described(dir) {
  const m = DESCRIBED.exec(readFileSync(join(dir, "sw.js"), "utf8"));
  if (m === null) throw new Error(`${join(dir, "sw.js")}: no description of its build`);
  return JSON.parse(JSON.parse(m[0]));
}

/** The worker's shell kept, all of it (the build's own count). */
const shellCount = (dir) => described(dir).shell.length;

/** How many of the skins' pictures Home shows, all loaded; null until they are. */
const HOME_PICTURES = `(() => {
  const all = [...document.querySelectorAll('img[src*="/skins/"]')];
  return all.length > 0 && all.every((i) => i.complete && i.naturalWidth > 0) ? all.length : null;
})()`;

/** Which of the files the page got are not this build's: every file of its shell and every one the page asked for,
 *  asked again of the worker in control, against the build's bytes; and how many of the skins' were among them. */
async function olderFiles(page) {
  const sums = await page.eval(`(async () => {
    const base = document.baseURI;
    const asked = performance.getEntriesByType("resource").map((r) => r.name).filter((n) => n.startsWith(base));
    const all = new Set([...${JSON.stringify(described(site).shell)}.map((n) => new URL(n, base).href), ...asked]);
    const out = {};
    for (const url of all) {
      const bytes = await fetch(url).then((r) => (r.ok ? r.arrayBuffer() : null));
      if (bytes === null) continue;
      const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
      out[url.slice(base.length)] = [...sum].map((x) => x.toString(16).padStart(2, "0")).join("");
    }
    return out;
  })()`);
  const files = Object.entries(sums)
    .map(([asked, sum]) => [asked.replace(/\?.*$/, ""), sum])
    .filter(([name]) => name !== "" && name !== PAGE && existsSync(join(site, name)));
  const own = (name) =>
    createHash("sha256")
      .update(readFileSync(join(site, name)))
      .digest("hex");
  return {
    files: files.length,
    pictures: files.filter(([name]) => name.startsWith("skins/")).length,
    older: files.filter(([name, sum]) => own(name) !== sum).map(([name]) => name),
  };
}

async function shot(page, name) {
  if (shots === null) return null;
  mkdirSync(shots, { recursive: true });
  const { data } = await page.send("Page.captureScreenshot", { format: "png" });
  const file = join(resolve(shots), `${name}.png`);
  writeFileSync(file, Buffer.from(data, "base64"));
  return file;
}

async function phoneView(page, ua) {
  await page.send("Emulation.setDeviceMetricsOverride", {
    width: 390,
    height: 844,
    deviceScaleFactor: 3,
    mobile: true,
  });
  await page.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await page.send("Emulation.setUserAgentOverride", { userAgent: ua });
}

const UA = {
  android:
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Mobile Safari/537.36",
  iphone:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1",
};

/** The files under `dir`, by their paths from it (`/`-separated). */
function filesOf(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => relative(dir, join(e.parentPath, e.name)).split(sep).join("/"));
}

/** Whether a page of another build may ask for the kept file `name` under this same name (none has its sum in it). */
const nameStays = (name) =>
  name in KEPT_UNSUMMED || name.startsWith("skins/") || unsummed([{ name, bytes: "" }]).length > 0;

/** Another build of the same app than `from`, made in `to` as two builds of different sources differ: every script
 *  under another sum, wherever it is named, `mark` in the page, the worker's description of the new names. With
 *  `others`, each kept file whose name stays has other bytes too (a line end more), and the page the skins' sums of
 *  its own. Its version. */
function anotherBuild(from, to, mark, others = false) {
  rmSync(to, { recursive: true, force: true });
  cpSync(from, to, { recursive: true });
  const was = described(from);
  const scripts = [...was.shell, ...was.later].filter((n) => n.endsWith(".js") && !nameStays(n));
  const named = new Map(
    scripts.map((n) => {
      const file = n.slice(n.lastIndexOf("/") + 1);
      const last = file.at(-4);
      return [file, `${file.slice(0, -4)}${last === "0" ? "1" : "0"}.js`];
    }),
  );
  const renamed = (text) => text.replace(/[\w.-]+-[\w-]{8}\.js/g, (n) => named.get(n) ?? n);
  for (const n of filesOf(to)) {
    if (![".js", ".html", ".css"].includes(extname(n))) continue;
    const text = readFileSync(join(to, n), "utf8");
    const now = renamed(text);
    if (now !== text) writeFileSync(join(to, n), now);
  }
  for (const n of scripts) renameSync(join(to, n), join(to, renamed(n)));
  const page = join(to, "index.html");
  const title = "<title>";
  writeFileSync(page, readFileSync(page, "utf8").replace(title, `<meta name="x-build" content="${mark}" />${title}`));
  if (others) {
    for (const n of filesOf(to)) {
      if (n === "index.html" || !(was.shell.includes(n) || n.startsWith("skins/")) || !nameStays(n)) continue;
      appendFileSync(join(to, n), "\n");
    }
    const [sums, own] = [skinSums(join(from, "skins")), skinSums(join(to, "skins"))];
    const summed = (text) => Object.keys(sums).reduce((t, id) => t.replaceAll(sums[id], own[id]), text);
    for (const n of filesOf(to).filter((f) => f.startsWith("assets/") && f.endsWith(".js"))) {
      const text = readFileSync(join(to, n), "utf8");
      const now = summed(text);
      if (now !== text) writeFileSync(join(to, n), now);
    }
  }
  const build = {
    version: createHash("sha256").update(`${mark} ${was.version}`).digest("hex").slice(0, 16),
    shell: was.shell.map(renamed),
    later: was.later.map(renamed),
  };
  const sw = join(to, "sw.js");
  const text = readFileSync(sw, "utf8");
  writeFileSync(
    sw,
    text.replace(DESCRIBED, () => JSON.stringify(JSON.stringify(build))),
  );
  return build.version;
}

// ---- the tests ---------------------------------------------------------------------------------------------------

const TESTS = {
  async installable(srv) {
    const b = await browser("installable");
    try {
      const page = await visit(b.cdp);
      await until(page, CONTROLLED, 60000, "the worker in control");
      const kept = await until(page, KEPT, 60000, "the shell kept");
      const manifest = await page.send("Page.getAppManifest");
      const { installabilityErrors } = await page.send("Page.getInstallabilityErrors");
      const parsed = JSON.parse(manifest.data ?? "{}");
      const served = (p) => srv.seen.findLast((s) => s.path === p && s.status === 200);
      // Chrome's own guess at `/favicon.ico` (the page names its icons) sometimes comes without the site's cookies and
      // is refused by the gate: reported apart, never a failure
      const guessed = (s) => s.path === "/favicon.ico";
      const without = srv.seen.filter(
        (s) => gateName !== null && !s.cookie && !s.path.startsWith("/pass/") && !guessed(s),
      );
      const ok =
        manifest.errors.length === 0 &&
        installabilityErrors.length === 0 &&
        kept.files >= shellCount(site) &&
        served("/manifest.webmanifest")?.type === "application/manifest+json" &&
        served("/sw.js")?.cache === "no-cache" &&
        without.length === 0;
      return {
        ok,
        manifestUrl: manifest.url,
        manifestErrors: manifest.errors,
        installabilityErrors,
        start_url: parsed.start_url,
        display_override: parsed.display_override,
        kept,
        shell: shellCount(site),
        manifestType: served("/manifest.webmanifest")?.type,
        workerCache: served("/sw.js")?.cache,
        withoutCookie: without.map((s) => `${s.status} ${s.path} (${s.dest}${s.worker ? ", worker script" : ""})`),
        withCookie: gateName === null ? null : srv.seen.filter((s) => s.cookie).length,
        guessedWithoutCookie: srv.seen.filter((s) => gateName !== null && !s.cookie && guessed(s)).map((s) => s.status),
        // what the install itself asks for — the manifest, the worker's script, the icons, the worker's own fetches of
        // its shell (no destination) — each with whether it carried the code's cookie
        installRequests: srv.seen
          .filter((s) => /manifest|sw\.js|icon|touch/.test(s.path) || s.dest === "empty")
          .map((s) => `${s.status} ${s.path} ${s.dest || "-"}${s.worker ? " worker-script" : ""} cookie=${s.cookie}`)
          .filter((v, i, a) => a.indexOf(v) === i),
      };
    } finally {
      await b.close();
    }
  },

  async offline(srv) {
    const b = await browser("offline");
    try {
      const page = await visit(b.cdp);
      await until(page, CONTROLLED, 60000, "the worker in control");
      await until(page, KEPT, 60000, "the shell kept");
      await until(page, `(${READY}) === "ready"`, 120000, "the app started online");
      await srv.stop();
      const before = srv.seen.length;
      await page.send("Page.navigate", { url: `${ORIGIN}/` });
      await sleep(500);
      const phase = await until(page, `(${READY}) === "ready" || (${READY}) === "failed" ? (${READY}) : null`, 120000);
      const shown = await page.eval(`document.title + " | " + (document.querySelector("header")?.textContent ?? "")`);
      await srv.start();
      return {
        ok: phase === "ready" && srv.seen.length === before,
        phase,
        shown,
        requestsWhileOff: srv.seen.length - before,
      };
    } finally {
      await b.close();
    }
  },

  async update(srv, ctx) {
    const b = await browser("update");
    try {
      const page = await visit(b.cdp);
      await until(page, CONTROLLED, 60000, "the worker in control");
      const first = await until(page, KEPT, 60000, "the shell kept");
      await until(page, `(${READY}) === "ready"`, 120000, "the app started");
      const later = join(profiles, "later-build");
      const version = anotherBuild(site, later, "later");
      ctx.serve(later);
      await page.eval(`navigator.serviceWorker.getRegistration().then((r) => r.update()).then(() => true)`);
      try {
        await until(page, `document.body.textContent.includes("A new version is ready")`, 90000, "the notice");
      } catch (e) {
        // where the later build's worker stands, and what the server answered it
        const where = await page.eval(`navigator.serviceWorker.getRegistration().then(async (r) => JSON.stringify({
          installing: r.installing?.state ?? null, waiting: r.waiting?.state ?? null, active: r.active?.state ?? null,
          caches: await caches.keys() }))`);
        const failed = srv.seen.filter((s) => s.status >= 400).map((s) => `${s.status} ${s.path}`);
        throw new Error(`${e.message}: ${where}; failed: ${failed.join(", ")}`, { cause: e });
      }
      await sleep(1000); // the toast's entrance
      const notice = await shot(page, "update-notice");
      await page.eval(
        `[...document.querySelectorAll("button")].find((b) => b.textContent === "Reload").click() || true`,
      );
      await until(page, `document.querySelector('meta[name="x-build"]')?.content === "later"`, 60000, "the later page");
      await until(page, `(${READY}) === "ready"`, 120000, "the later app started");
      const now = await until(page, KEPT, 60000, "one cache");
      return {
        ok: now.cache === `ngfxe-app-${version}` && now.cache !== first.cache,
        first: first.cache,
        now: now.cache,
        notice,
      };
    } finally {
      await b.close();
    }
  },

  async older(srv, ctx) {
    const b = await browser("older");
    try {
      const older = join(profiles, "older-build");
      const version = anotherBuild(site, older, "older", true);
      ctx.serve(older);
      const first = await visit(b.cdp);
      await until(first, CONTROLLED, 60000, "the older build's worker in control");
      await until(first, KEPT, 60000, "its shell kept");
      // opened again under that worker, which keeps the pictures Home shows
      await first.send("Page.reload", {});
      await until(first, `(${READY}) === "ready"`, 120000, "the older page started");
      const pictures = await until(first, HOME_PICTURES, 60000, "Home's pictures");
      // the deploy: this build, its worker not there yet (a page that starts installs it a little later)
      ctx.serve((path) => (path === "/sw.js" ? older : site));
      const errors = [];
      const page = await openPage(b.cdp, `${ORIGIN}/`, (line) => {
        if (/^exception|^console\.error/.test(line)) errors.push(line);
      });
      const started = await until(
        page,
        `document.querySelector('meta[name="x-build"]') === null && (${READY}) === "ready"`,
        60000,
        "the page started under the older build's worker",
      ).catch(() => false);
      const under = started ? await until(page, KEPT, 60000, "one cache") : null;
      if (started) await until(page, HOME_PICTURES, 60000, "Home's pictures");
      const got = await olderFiles(page);
      // what an older copy does no harm for, each with its reason
      const unexplained = got.older.filter((n) => !(n in KEPT_UNSUMMED));
      let after = null;
      if (started) {
        // this build's worker: it takes the page over, and the next start has nothing older
        ctx.serve(site);
        await first.eval(`navigator.serviceWorker.getRegistration().then((r) => r.update()).then(() => true)`);
        const own = `ngfxe-app-${described(site).version}`;
        await until(page, `(${KEPT}).then((k) => k?.cache === ${JSON.stringify(own)})`, 90000, "this build's worker");
        await page.send("Page.reload", {});
        await until(page, `(${READY}) === "ready"`, 120000, "the page started again");
        await until(page, HOME_PICTURES, 60000, "Home's pictures");
        after = await olderFiles(page);
      }
      return {
        // the older worker did answer: the files whose names stay came from it
        ok:
          started === true &&
          under.cache === `ngfxe-app-${version}` &&
          got.older.includes("appearance.js") &&
          unexplained.length === 0 &&
          got.pictures > 0 &&
          after.older.length === 0 &&
          after.pictures > 0 &&
          errors.length === 0,
        started,
        kept: pictures,
        under,
        got,
        unexplained,
        after,
        errors,
      };
    } finally {
      await b.close();
    }
  },

  async banner() {
    const b = await browser("banner");
    try {
      const page = await openPage(b.cdp, "about:blank");
      await phoneView(page, UA.android);
      const p2 = page;
      await p2.send("Page.navigate", { url: gateName === null ? `${ORIGIN}/` : `${ORIGIN}/pass/#${gateCode}` });
      await until(p2, `location.pathname === "/" && document.readyState === "complete"`);
      await p2.eval(`localStorage.setItem("ngfxe.install.ran", "1") || true`);
      await until(p2, CONTROLLED, 60000, "the worker in control");
      await p2.send("Page.reload", {});
      await until(p2, `(${READY}) === "ready"`, 120000, "the app started");
      const media = await p2.eval(`matchMedia("(pointer: coarse) and (hover: none)").matches`);
      const shown = await until(
        p2,
        `document.querySelector("[data-install-offer]")?.dataset.installOffer ?? null`,
        60000,
        "the offer",
      );
      const picture = await shot(p2, "install-banner-390x844");
      await p2.eval(
        `[...document.querySelectorAll("[data-install-offer] button")].find((b) => b.textContent === "Not now").click() || true`,
      );
      await sleep(300);
      const gone = await p2.eval(`document.querySelector("[data-install-offer]") === null`);
      await p2.send("Page.reload", {});
      await until(p2, `(${READY}) === "ready"`, 120000, "the app started again");
      await sleep(3000);
      const stays = await p2.eval(`document.querySelector("[data-install-offer]") === null`);
      return {
        ok: media && shown === "banner" && gone && stays,
        touch: media,
        shown,
        dismissed: gone && stays,
        picture,
      };
    } finally {
      await b.close();
    }
  },

  async ios() {
    const b = await browser("ios");
    try {
      const page = await openPage(b.cdp, "about:blank");
      await phoneView(page, UA.iphone);
      await page.send("Page.navigate", { url: gateName === null ? `${ORIGIN}/` : `${ORIGIN}/pass/#${gateCode}` });
      await until(page, `location.pathname === "/" && document.readyState === "complete"`);
      await page.eval(`localStorage.setItem("ngfxe.install.ran", "1") || true`);
      await page.send("Page.reload", {});
      await until(page, `(${READY}) === "ready"`, 120000, "the app started");
      const shown = await until(
        page,
        `document.querySelector("[data-install-offer]")?.dataset.installOffer ?? null`,
        30000,
        "the hint",
      );
      const words = await page.eval(`document.querySelector("[data-install-offer]").textContent`);
      const picture = await shot(page, "ios-hint-390x844");
      // the sign's name is kept on one line by its spaces
      return { ok: shown === "ios" && /Add\sto\sHome\sScreen/.test(words), shown, words, picture };
    } finally {
      await b.close();
    }
  },

  async desktop() {
    const b = await browser("desktop");
    try {
      const page = await visit(b.cdp);
      await page.eval(`localStorage.setItem("ngfxe.install.ran", "1") || true`);
      await until(page, CONTROLLED, 60000, "the worker in control");
      await page.send("Page.reload", {});
      await until(page, `(${READY}) === "ready"`, 120000, "the app started");
      await sleep(5000);
      const offer = await page.eval(`document.querySelector("[data-install-offer]") === null`);
      const { installabilityErrors } = await page.send("Page.getInstallabilityErrors");
      return { ok: offer && installabilityErrors.length === 0, noOffer: offer, installabilityErrors };
    } finally {
      await b.close();
    }
  },

  async start(srv) {
    if (gateName === null) return { ok: false, why: "start needs --gate (a gated site's render)" };
    const manifest = JSON.parse(readFileSync(join(site, "manifest.webmanifest"), "utf8"));
    const b = await browser("start");
    try {
      // the installed app's first start: its own cookie jar, empty
      const page = await openPage(b.cdp, `${ORIGIN}/${manifest.start_url}`);
      await until(page, `document.querySelector("#actions form input") !== null`, 30000, "the form");
      const asked = await page.eval(`document.getElementById("words").textContent`);
      const form = await shot(page, "start-form");
      await page.eval(`document.querySelector("#actions form input").focus() || true`);
      await page.send("Input.insertText", { text: `${ORIGIN}/pass/#${gateCode}` });
      await page.eval(`document.querySelector("#actions form").requestSubmit() || true`);
      await until(page, `location.pathname === "/" && document.readyState === "complete"`, 30000, "the app");
      await until(page, `(${READY}) === "ready"`, 120000, "the app started");
      // started again: straight on
      await page.send("Page.navigate", { url: `${ORIGIN}/${manifest.start_url}` });
      await sleep(300);
      await until(page, `location.pathname === "/" && document.readyState === "complete"`, 30000, "the app again");
      await until(page, `(${READY}) === "ready"`, 120000, "the app started again");
      const formAgain = await page.eval(`document.querySelector("#actions form") !== null`);
      // and offline: the worker opens its kept page
      await until(page, CONTROLLED, 60000, "the worker in control");
      await until(page, KEPT, 60000, "the shell kept");
      await srv.stop();
      await page.send("Page.navigate", { url: `${ORIGIN}/${manifest.start_url}` });
      await sleep(500);
      const offline = await until(page, `location.pathname === "/" && (${READY}) === "ready"`, 120000, "offline start");
      await srv.start();
      return {
        ok: manifest.start_url === "pass/?start" && !formAgain && offline === true,
        start_url: manifest.start_url,
        asked,
        form,
      };
    } finally {
      await b.close();
    }
  },
};

// ---- run ---------------------------------------------------------------------------------------------------------

/** What is served: a folder, or a folder by the path asked. */
let served = site;
const ctx = { serve: (what) => (served = what) };
const srv = host((path) => (typeof served === "function" ? served(path) : served));
try {
  await srv.start();
} catch (e) {
  console.error(`pwa: the server could not listen on 127.0.0.1:${port}: ${e.message} -- no test runs`);
  process.exit(2);
}
let failed = 0;
for (const name of tests) {
  const t = TESTS[name];
  if (!t) {
    console.log(JSON.stringify({ test: name, ok: false, error: "no such test" }));
    failed++;
    continue;
  }
  served = site;
  srv.seen.length = 0;
  try {
    const r = await t(srv, ctx);
    console.log(JSON.stringify({ test: name, ...r }));
    if (!r.ok) failed++;
  } catch (e) {
    console.log(JSON.stringify({ test: name, ok: false, error: String(e?.stack ?? e) }));
    failed++;
  }
}
await srv.stop();
process.exit(failed === 0 ? 0 : 1);
