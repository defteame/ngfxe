// SPDX-License-Identifier: MPL-2.0
//
// The wait on Argo CD against a stand-in of Argo CD's API (`node --test deploy/argocd`; `cargo xtask deploy check`
// runs it): landed, a timeout, a wrong version or digest, degraded, a failed sync, refused, superseded, unreachable --
// and its log and summary clean (the version, the digest, the states and the time alone).

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { compare, liveImages, main, options, wait } from "./wait.mjs";

const APP = "ngfxe-gateway-dev";
const VERSION = "0.1.1-dev.17";
const DIGEST = `sha256:${"ab".repeat(32)}`;
const OTHER = `sha256:${"cd".repeat(32)}`;
const TOKEN = "eyJ.the-ci-token.sig";
const SECRET_WORDS = "pod ngfxe-gateway-7f9c rejected on 10.0.1.20: SECRET-DETAIL";

/** An application as Argo CD's API gives it: the chart first among its sources, the wiring second. */
function app({
  version = VERSION,
  digest = DIGEST,
  sync = "Synced",
  health = "Healthy",
  phase = "Succeeded",
  retries = 0,
}) {
  return {
    metadata: { name: APP },
    spec: {
      sources: [
        { repoURL: "ghcr.io/x/charts", chart: "ngfxe-gateway" },
        { repoURL: "git@x:p.git", ref: "platform" },
      ],
      syncPolicy: { retry: { limit: 5 } },
    },
    status: {
      sync: { status: sync, revisions: [version, "0123abc"] },
      health: { status: health, message: SECRET_WORDS },
      summary: {},
      conditions: [{ type: "SyncError", message: SECRET_WORDS }],
      operationState: {
        phase,
        message: SECRET_WORDS,
        retryCount: retries,
        syncResult: { revisions: [version, "0123abc"] },
      },
      resources: [{ kind: "Deployment", name: "ngfxe-gateway", health: { status: health, message: SECRET_WORDS } }],
    },
    // the stand-in's own: what its managed resources' live Deployment runs (Argo CD v3.5's summary lists no images)
    _image: `registry:5000/ngfxe-gateway@${digest}`,
  };
}

/** Argo CD's managed resources of `a`: its live Deployment running `a._image`. */
function managed(a) {
  const live = {
    kind: "Deployment",
    spec: { template: { spec: { containers: [{ name: "gateway", image: a._image }] } } },
  };
  return {
    items: [
      { kind: "ConfigMap", name: "ngfxe-gateway", liveState: JSON.stringify({ data: { note: SECRET_WORDS } }) },
      { kind: "Deployment", name: "ngfxe-gateway", liveState: JSON.stringify(live) },
    ],
  };
}

/** A stand-in Argo CD: each request answered by the next of `answers` (the last repeated); the requests kept. */
async function standIn(answers) {
  const seen = [];
  let i = 0;
  let current = null;
  const server = createServer((req, res) => {
    seen.push({ url: req.url, headers: req.headers });
    if (req.url.endsWith("/managed-resources")) {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify(managed(current)));
      return;
    }
    const a = answers[Math.min(i++, answers.length - 1)];
    current = a;
    if (typeof a === "number") {
      res.writeHead(a, a === 302 ? { Location: "https://team.cloudflareaccess.com/login" } : {});
      res.end(JSON.stringify({ message: SECRET_WORDS }));
      return;
    }
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify(a));
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  return { server: `http://127.0.0.1:${port}`, seen, close: () => new Promise((r) => server.close(r)) };
}

/** The wait against `answers`, on a clock of its own (no real waiting): its result, the lines it logged, the requests. */
async function run(answers, extra = {}) {
  const s = await standIn(answers);
  let clock = 0;
  const lines = [];
  try {
    const result = await wait(
      {
        server: s.server,
        app: APP,
        token: TOKEN,
        accessId: "access-id.access",
        accessSecret: "access-secret",
        version: VERSION,
        digest: DIGEST,
        env: "dev",
        limitMs: 600_000,
        intervalMs: 10_000,
        ...extra,
      },
      { now: () => clock, sleep: async (ms) => void (clock += ms), log: (l) => lines.push(l) },
    );
    return { ...result, lines, seen: s.seen, clock };
  } finally {
    await s.close();
  }
}

/** Nothing of Argo CD's words, no token, no address in what the wait says. */
function clean(r) {
  for (const l of [...r.lines, r.line]) {
    assert.ok(!l.includes("SECRET-DETAIL") && !l.includes("10.0.1.20"), `not clean: ${l}`);
    assert.ok(!l.includes(TOKEN) && !l.includes("access-secret") && !l.includes("127.0.0.1"), `not clean: ${l}`);
  }
}

test("landed: a refresh first, then looks until the version, the digest, Synced and Healthy", async () => {
  const r = await run([
    app({ version: "0.1.1-dev.16", digest: OTHER }),
    app({ version: "0.1.1-dev.16", digest: OTHER }),
    app({ sync: "OutOfSync", health: "Progressing", phase: "Running" }),
    app({ health: "Progressing", phase: "Running" }),
    app({}),
  ]);
  assert.equal(r.ok, true, r.line);
  assert.equal(r.line, `gateway landed in dev: ${VERSION}, ${DIGEST}, 40 s`);
  assert.equal(r.seen[0].url, `/api/v1/applications/${APP}?refresh=normal`);
  const looks = r.seen.filter((x) => !x.url.endsWith("/managed-resources"));
  assert.ok(looks.slice(1).every((x) => x.url === `/api/v1/applications/${APP}`));
  // the live Deployment asked once the application stood synced and healthy at the version
  assert.equal(r.seen.at(-1).url, `/api/v1/applications/${APP}/managed-resources`);
  for (const x of r.seen) {
    assert.equal(x.headers.authorization, `Bearer ${TOKEN}`);
    assert.equal(x.headers["cf-access-client-id"], "access-id.access");
    assert.equal(x.headers["cf-access-client-secret"], "access-secret");
  }
  assert.deepEqual(r.lines, [
    "dev: sync Synced, health Healthy, at 0.1.1-dev.16 (0 s)",
    "dev: sync OutOfSync, health Progressing, at 0.1.1-dev.17 (20 s)",
    "dev: sync Synced, health Progressing, at 0.1.1-dev.17 (30 s)",
    "dev: sync Synced, health Healthy, at 0.1.1-dev.17 (40 s)",
  ]);
  clean(r);
});

test("a timeout: the application never at the run's version, red at the limit with its last states", async () => {
  const r = await run([app({ version: "0.1.1-dev.16", digest: OTHER })]);
  assert.equal(r.ok, false);
  assert.equal(r.clock, 600_000);
  assert.equal(
    r.line,
    `gateway not landed in dev: timeout (sync Synced, health Healthy, at 0.1.1-dev.16), 10 min 0 s -- see Argo CD's application ${APP}`,
  );
  clean(r);
});

test("a wrong version or digest is no landing", async () => {
  const older = await run([app({ version: "0.1.0" })], { limitMs: 60_000 });
  assert.equal(older.ok, false);
  assert.match(older.line, /: timeout \(sync Synced, health Healthy, at 0\.1\.0\)/);
  const digest = await run([app({ digest: OTHER })], { limitMs: 60_000 });
  assert.equal(digest.ok, false, "the version, another image (the live Deployment's)");
  assert.match(digest.line, /: timeout /);
  clean(older);
  clean(digest);
});

test("degraded at this version for two minutes: red, its class alone", async () => {
  const r = await run([app({ health: "Progressing" }), app({ health: "Degraded" })]);
  assert.equal(r.ok, false);
  assert.match(
    r.line,
    /^gateway not landed in dev: degraded \(sync Synced, health Degraded, at 0\.1\.1-dev\.17\), 2 min 10 s -- see/,
  );
  clean(r);
  const healed = await run([app({ health: "Degraded" }), app({ health: "Degraded" }), app({})]);
  assert.equal(healed.ok, true, "a Degraded that passes is borne");
});

test("a sync failed at this version, its retries spent: red at once", async () => {
  const r = await run([app({ sync: "OutOfSync", health: "Healthy", phase: "Failed", retries: 5 })]);
  assert.equal(r.ok, false);
  assert.match(
    r.line,
    /^gateway not landed in dev: sync failed \(sync OutOfSync, health Healthy, at 0\.1\.1-dev\.17\), 0 s/,
  );
  clean(r);
  const retrying = await run([app({ sync: "OutOfSync", phase: "Failed", retries: 2 }), app({})]);
  assert.equal(retrying.ok, true, "a failure Argo CD still retries is waited out");
});

test("refused: Argo CD's 401 or 403, Access's redirect to its sign-in", async () => {
  for (const code of [401, 403, 302]) {
    const r = await run([code]);
    assert.equal(r.ok, false);
    assert.equal(r.line, `gateway not landed in dev: refused, 0 s -- see Argo CD's application ${APP}`);
    clean(r);
  }
  const gone = await run([404]);
  assert.match(gone.line, /: no such application,/);
});

test("superseded: a newer version synced and healthy is green, and says so", async () => {
  const r = await run([app({ version: "0.2.0", digest: OTHER })], { version: "0.1.1" });
  assert.equal(r.ok, true);
  assert.equal(r.line, "gateway in dev: 0.1.1 superseded by 0.2.0 (synced, healthy), 0 s");
  const older = await run([app({ version: "0.1.0", digest: OTHER })], { version: "0.1.1", limitMs: 30_000 });
  assert.equal(older.ok, false, "an older one is not");
});

test("unreachable: no answer before the limit", async () => {
  let clock = 0;
  const r = await wait(
    {
      server: "http://127.0.0.1:9",
      app: APP,
      token: TOKEN,
      version: VERSION,
      digest: DIGEST,
      env: "dev",
      limitMs: 30_000,
      intervalMs: 10_000,
    },
    {
      fetch: async () => {
        throw new Error("ECONNREFUSED 127.0.0.1:9");
      },
      now: () => clock,
      sleep: async (ms) => void (clock += ms),
      log: () => {},
    },
  );
  assert.equal(r.ok, false);
  assert.equal(r.line, `gateway not landed in dev: unreachable, 30 s -- see Argo CD's application ${APP}`);
});

test("the images: the live Deployment's (Argo CD v3.5's summary lists none), or the summary's where it lists them", async () => {
  assert.deepEqual(liveImages(managed(app({}))), [`registry:5000/ngfxe-gateway@${DIGEST}`]);
  assert.deepEqual(liveImages({ items: [{ kind: "Deployment", liveState: "null" }, { kind: "Service" }] }), []);
  const listed = app({});
  listed.status.summary = { images: [`registry:5000/ngfxe-gateway@${DIGEST}`] };
  const r = await run([listed]);
  assert.equal(r.ok, true, r.line);
  assert.ok(!r.seen.some((x) => x.url.endsWith("/managed-resources")), "the summary's images enough");
});

test("SemVer's order: a build below its release, builds by number", () => {
  assert.equal(compare("0.1.1-dev.17", "0.1.1"), -1);
  assert.equal(compare("0.1.1-dev.9", "0.1.1-dev.10"), -1);
  assert.equal(compare("0.2.0", "0.1.1"), 1);
  assert.equal(compare("0.1.1", "0.1.1"), 0);
  assert.equal(compare("x", "0.1.1"), null);
});

test("its options: each one missing named, never a value; a bad version or digest refused", () => {
  const env = {
    NGFXE_ARGOCD: "https://argocd.example",
    NGFXE_ARGOCD_APP: APP,
    ARGOCD_TOKEN: TOKEN,
    VERSION,
    DIGEST,
  };
  assert.equal(options(env).limitMs, 600_000);
  assert.equal(options(env).intervalMs, 10_000);
  assert.throws(() => options({ ...env, ARGOCD_TOKEN: "" }), /no ARGOCD_TOKEN$/);
  assert.throws(() => options({ ...env, VERSION: "v1" }), /VERSION is no SemVer/);
  assert.throws(() => options({ ...env, DIGEST: "latest" }), /DIGEST is no sha256/);
});

test("the script: its exit code, its summary's line, a clean log", async () => {
  const s = await standIn([app({})]);
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-wait-"));
  try {
    const summary = join(dir, "summary.md");
    const script = fileURLToPath(new URL("./wait.mjs", import.meta.url));
    const child = spawn(process.execPath, [script], {
      env: {
        ...process.env,
        NGFXE_ARGOCD: s.server,
        NGFXE_ARGOCD_APP: APP,
        ARGOCD_TOKEN: TOKEN,
        VERSION,
        DIGEST,
        ENVIRONMENT: "dev",
        LIMIT: "30",
        INTERVAL: "1",
        GITHUB_STEP_SUMMARY: summary,
      },
    });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    const code = await new Promise((r) => child.on("close", r));
    assert.equal(code, 0, out);
    assert.match(
      readFileSync(summary, "utf8"),
      new RegExp(`^gateway landed in dev: ${VERSION}, ${DIGEST}, \\d+ s\\n$`),
    );
    assert.ok(!out.includes(TOKEN) && !out.includes("SECRET-DETAIL"), out);
    assert.equal(await main({ VERSION }), 2, "a usage error");
  } finally {
    await s.close();
    rmSync(dir, { recursive: true, force: true });
  }
});
