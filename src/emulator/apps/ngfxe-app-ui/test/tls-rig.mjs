// SPDX-License-Identifier: MPL-2.0
// The local TLS rig: the access code's cookie, from the access link's page to the gateway, sent by the app's module
// worker with `credentials: "include"`, proven in headless Chrome over HTTPS. Everything is the run's own: a throwaway
// CA and server certificate made with openssl in --tmp (named to Chrome by its key,
// `--ignore-certificate-errors-spki-list`, in its own profile; no trust store touched), `app.ngfxe.test` and
// `gw.ngfxe.test` mapped to the loopback by Chrome's resolver rules (same-site, as `app.` and `gw.` of ngfxe.com are),
// the site served over TLS from --app and --site behind the edge's rule (no path but `/pass/` without the cookie: a
// `403` with no CORS), and the gateway (`--gateway`, env dev, its gate the code's SHA-256, the canned internet) behind
// a TLS front with its own edge rule.
//
//   node test/tls-rig.mjs --app DIR --site DIR --gateway EXE --canned DIR --tmp DIR
//
// --app is the web build's app (its `index.html`, `pass/`); --site the rig's environment files as the render writes
// them (`env.json` naming `https://gw.ngfxe.test/api/internet/v1` and the gate for `ngfxe.test`, `_headers`,
// `pass/gate.json`); --canned the canned internet. A JSON line per check, exit 0 when all passed:
// - `edge`: the app without the code: the edge's refusal, the app never loaded;
// - `pass`: `/pass/#<code>`: the cookie kept for the domain, the fragment gone, the app at `/`, its core ready;
// - `relay`: the core's `GET` to the relay from its module worker, with the cookie, past the gateway's gate;
// - `post`: a `POST` from the worker: the preflight without a cookie (the edge lets `OPTIONS` through), the request
//   with it, answered by the gateway after its gate (`400` for an undecodable body);
// - `rotated`: the code changed at the edge while the page is open: the `env.json` probe refused (`403`);
// - `no-link`: `/pass/` without a code: how to get in, and *Forget code*, which deletes it;
// - `mode`: the access page's colour mode behind the edge and under the site's policy (dark where none is kept, light
//   where light is), set by its script, so a script the edge or policy stops fails it.

import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes, X509Certificate } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer as https } from "node:https";
import { request as http } from "node:http";
import { extname, isAbsolute, join, normalize, relative, resolve, sep } from "node:path";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { headersOf, readHeaders } from "../../../../../tools/browser/site-headers.mjs";

const args = process.argv.slice(2);
const opt = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : null;
};
const [app, site, gateway, canned, tmp] = ["--app", "--site", "--gateway", "--canned", "--tmp"].map(opt);
if (!app || !site || !gateway || !canned || !tmp) {
  console.error("usage: node test/tls-rig.mjs --app DIR --site DIR --gateway EXE --canned DIR --tmp DIR");
  process.exit(2);
}
mkdirSync(tmp, { recursive: true });

const say = (r) => console.log(JSON.stringify(r));
const APP = "app.ngfxe.test";
const GW = "gw.ngfxe.test";
const ORIGIN = `https://${APP}`;
const gate = JSON.parse(readFileSync(join(site, "pass", "gate.json"), "utf8"));
const COOKIE = gate.cookie;
// the code: 128 random bits, base64url (22 characters), this run's alone
let code = randomBytes(16).toString("base64url");
const sha256 = (s) => createHash("sha256").update(s).digest("hex");

// ---- the throwaway CA and the rig's certificate (openssl, in --tmp) ----
function openssl(...a) {
  const r = spawnSync("openssl", a, { cwd: tmp, encoding: "utf8" });
  if (r.status !== 0) throw new Error(`openssl ${a.join(" ")}: ${r.stderr || r.error}`);
}
writeFileSync(join(tmp, "ca.cnf"), "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=ngfxe TLS rig, throwaway\n");
writeFileSync(join(tmp, "leaf.cnf"), "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=ngfxe.test\n");
writeFileSync(
  join(tmp, "leaf.ext"),
  `subjectAltName=DNS:${APP},DNS:${GW}\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n`,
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
const tls = { key: readFileSync(join(tmp, "leaf.key")), cert: readFileSync(join(tmp, "leaf.pem")) };
const spki = createHash("sha256")
  .update(new X509Certificate(tls.cert).publicKey.export({ type: "spki", format: "der" }))
  .digest("base64");

// ---- the site, over TLS, its headers the render's `_headers`, the edge's rule in front ----
const headerRules = readHeaders(readFileSync(join(site, "_headers"), "utf8"));
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".ini": "text/plain; charset=utf-8",
};
const hasCode = (req) => (req.headers.cookie ?? "").split(";").some((c) => c.trim() === `${COOKIE}=${code}`);
const seen = [];

const siteServer = https(tls, (req, res) => {
  const path = decodeURIComponent(new URL(req.url, ORIGIN).pathname);
  if (!path.startsWith("/pass/") && !hasCode(req)) {
    res.writeHead(403, { "Content-Type": "text/plain" }).end("blocked by the rig's edge (no access code)");
    return;
  }
  let file = null;
  for (const root of [site, app]) {
    const f = normalize(join(root, path));
    const rel = relative(root, f);
    if (rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) break;
    const g = existsSync(f) && statSync(f).isDirectory() ? join(f, "index.html") : f;
    if (existsSync(g) && statSync(g).isFile() && !g.endsWith("_headers")) {
      file = g;
      break;
    }
  }
  const headers = headersOf(headerRules, path);
  if (file === null) {
    res.writeHead(404, { ...headers, "Content-Type": "text/plain" }).end("no such file");
    return;
  }
  res.writeHead(200, { ...headers, "Content-Type": TYPES[extname(file)] ?? "application/octet-stream" });
  res.end(readFileSync(file));
});

// ---- the gateway, env dev, its gate the code's hash, behind a TLS front with the gateway's edge rule ----
let gw = null;
function startGateway() {
  gw = spawn(gateway, ["serve"], {
    env: {
      ...process.env,
      NGFXE_GW_ENV: "dev",
      NGFXE_GW_ORIGIN: ORIGIN,
      NGFXE_GW_GATE: sha256(code),
      NGFXE_GW_BUILD: `sha256:${"0".repeat(64)}`,
      NGFXE_GW_LISTEN: "127.0.0.1:0",
      NGFXE_GW_ADMIN: "127.0.0.1:0",
      NGFXE_GW_METRICS_PORT: "0",
      NGFXE_GW_TRUST_CF: "0",
      NGFXE_GW_INTERNET: `canned:${resolve(canned)}`,
    },
    stdio: ["ignore", "ignore", "pipe"],
  });
  return new Promise((ok, fail) => {
    let text = "";
    gw.stderr.on("data", (d) => {
      text += d;
      const m = / on (127\.0\.0\.1:\d+),/.exec(text);
      if (m) ok(m[1]);
    });
    gw.on("exit", (c) => fail(new Error(`the gateway exited (${c}): ${text}`)));
  });
}
const listening = (server) =>
  new Promise((ok) => {
    server.listen(0, "127.0.0.1", () => ok(server.address().port));
  });

const gwAt = await startGateway();
const front = https(tls, (req, res) => {
  const cookie = hasCode(req);
  const entry = { method: req.method, path: req.url, cookie, origin: req.headers.origin ?? null, status: 0 };
  seen.push(entry);
  if (req.method !== "OPTIONS" && !cookie) {
    entry.status = 403;
    res.writeHead(403, { "Content-Type": "text/plain" }).end("blocked by the rig's edge (no access code)");
    return;
  }
  const [host, port] = gwAt.split(":");
  const up = http(
    { host, port: Number(port), method: req.method, path: req.url, headers: { ...req.headers, host: GW } },
    (r) => {
      entry.status = r.statusCode ?? 0;
      res.writeHead(r.statusCode ?? 502, r.headers);
      r.pipe(res);
    },
  );
  up.on("error", () => res.writeHead(502).end());
  req.pipe(up);
});
const [sitePort, gwPort] = [await listening(siteServer), await listening(front)];

// ---- the browser ----
const b = await launch({
  args: [
    `--host-resolver-rules=MAP ${APP}:443 127.0.0.1:${sitePort}, MAP ${GW}:443 127.0.0.1:${gwPort}`,
    `--ignore-certificate-errors-spki-list=${spki}`,
  ],
});
const results = [];
const check = (r) => {
  results.push(r);
  say(r);
};
try {
  const p = await openPage(b.cdp, `${ORIGIN}/`);
  await sleep(1500);
  const blocked = await p.eval("document.body ? document.body.innerText : ''");
  check({ test: "edge", ok: blocked.includes("blocked by the rig's edge"), said: blocked.slice(0, 80) });

  await p.send("Page.navigate", { url: `${ORIGIN}/pass/#${code}` });
  const at = await until(
    async () => {
      const href = await p.eval("location.href").catch(() => "");
      return href === `${ORIGIN}/` ? href : null;
    },
    30000,
    "the app after /pass/",
  ).catch(() => null);
  const ready = await until(() => p.state(), 60000, "the app's core").catch(() => null);
  const cookies = await p.eval("document.cookie");
  check({
    test: "pass",
    ok: at !== null && ready !== null && cookies.includes(`${COOKIE}=${code}`),
    at,
    history: await p.eval("history.length"),
  });

  // the core asked the relay at its hello, from its worker: with the cookie, past the gateway's gate
  const relay = `https://${GW}/api/internet/v1`;
  const asked = await until(
    () => seen.find((s) => s.method === "GET" && s.path === "/api/internet/v1") ?? null,
    30000,
    "the core's question to the relay",
  ).catch(() => null);
  const state = await p.state();
  const unavailable = state?.unavailable ?? [];
  check({
    test: "relay",
    ok:
      asked !== null &&
      asked.cookie &&
      asked.origin === ORIGIN &&
      asked.status === 200 &&
      !unavailable.some((u) => u.capability === "internet"),
    asked,
    unavailable,
  });

  // a POST from the core's module worker
  const worker = p.workers().find((w) => w.type === "worker" && /worker/.test(w.url));
  const posted = worker
    ? await p.evalIn(
        worker.session,
        `fetch(${JSON.stringify(relay)}, { method: "POST", mode: "cors", credentials: "include", headers: { "Content-Type": "application/octet-stream" }, body: new Uint8Array([0, 1, 2]) }).then((r) => r.status, (e) => String(e))`,
      )
    : "no worker";
  const pre = seen.find((s) => s.method === "OPTIONS");
  const post = seen.find((s) => s.method === "POST");
  check({
    test: "post",
    ok: posted === 400 && pre?.cookie === false && pre.status === 204 && post?.cookie === true && post.status === 400,
    worker: worker?.url ?? null,
    posted,
    preflight: pre ?? null,
    post: post ?? null,
  });

  // the code changed at the edge while the page is open
  code = randomBytes(16).toString("base64url");
  const probe = await p.eval(
    `fetch("env.json", { cache: "no-store", redirect: "manual" }).then((r) => r.type === "opaqueredirect" ? 0 : r.status, (e) => String(e))`,
  );
  check({ test: "rotated", ok: probe === 403, probe });

  // /pass/ without a code: how one gets in, and forgetting the one this browser holds
  await p.send("Page.navigate", { url: `${ORIGIN}/pass/` });
  const words = await until(
    async () => {
      const w = await p.eval("document.getElementById('words')?.textContent ?? ''").catch(() => "");
      return w === "Open the access link you were given." ? w : null;
    },
    15000,
    "the page's words",
  ).catch(() => null);
  const forgot = await p.eval(`(() => {
    const b = document.querySelector("#actions button");
    if (!b) return null;
    b.click();
    return document.cookie;
  })()`);
  check({
    test: "no-link",
    ok: words !== null && forgot !== null && !forgot.includes(`${COOKIE}=`),
    words,
  });

  // the access page's colour mode: none kept, then light kept, each once its script has said its words
  const shown = async (kept) => {
    await p.eval(
      kept === null
        ? `localStorage.removeItem("ngfxe.mode"); localStorage.removeItem("ngfxe.theme"); true`
        : `localStorage.setItem("ngfxe.mode", ${JSON.stringify(kept)}); true`,
    );
    await p.send("Page.navigate", { url: `${ORIGIN}/pass/` });
    const said = await until(
      async () => {
        const w = await p.eval("document.getElementById('words')?.textContent ?? ''").catch(() => "");
        return w === "Open the access link you were given." ? w : null;
      },
      15000,
      "the page's words",
    ).catch(() => null);
    const on = await p.eval(`({
      mode: document.documentElement.dataset.mode ?? null,
      scheme: getComputedStyle(document.documentElement).colorScheme,
      meta: document.querySelector('meta[name="color-scheme"]')?.getAttribute("content") ?? null,
    })`);
    return { kept, said: said !== null, ...on };
  };
  const none = await shown(null);
  const light = await shown("light");
  check({
    test: "mode",
    ok:
      none.said &&
      none.mode === "dark" &&
      none.scheme === "dark" &&
      light.said &&
      light.mode === "light" &&
      light.scheme === "light" &&
      light.meta === "light",
    none,
    light,
  });
} finally {
  await b.close();
  siteServer.close();
  front.close();
  gw?.kill();
}
process.exit(results.length === 7 && results.every((r) => r.ok) ? 0 : 1);
