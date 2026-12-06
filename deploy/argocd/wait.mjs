// SPDX-License-Identifier: MPL-2.0
//
// The wait on Argo CD: the last job of a run that published the gateway (each dev build of main, a release). The
// deployment pulls the chart by its environment's rule, so publishing does not mean it runs; this asks Argo CD until
// its application runs the chart at the run's version with the run's image digest, synced and healthy, or fails.
//
// - It asks for one refresh first (a read-only token may: Argo CD's application `get`), then looks every INTERVAL
//   seconds (10), LIMIT seconds at most (600).
// - Landed: the chart source's revision is VERSION, it is Synced and Healthy and no operation runs, and its live
//   Deployment runs DIGEST (its managed resources' live state: Argo CD v3.5's application summary lists no images). A
//   newer version synced and healthy (a rerun of an older release) is "superseded": green.
// - Red, with its class: "timeout" (the last sync and health said), "degraded" (Degraded at this version for two
//   minutes), "sync failed" (the operation failed at this version, its retries spent), "refused" (the token or the
//   Access service token turned away), "no such application", "unreachable" (no answer before the limit).
// - Its log and summary give only the version, the digest, the sync and health states and the time, and for a failure
//   its class and the application's name: never a condition's text, a resource, a message or an address (read those
//   in Argo CD).
//
// Its environment: NGFXE_ARGOCD (Argo CD's address), NGFXE_ARGOCD_APP (the application), ARGOCD_TOKEN (a token that
// may read that application alone), ARGOCD_ACCESS_ID and ARGOCD_ACCESS_SECRET (the Access service token in front of
// Argo CD; none where nothing is in front), VERSION, DIGEST, ENVIRONMENT (the summary's word), LIMIT, INTERVAL.
// Plain Node, nothing installed: the job that holds the token runs no build tool. Exit 0 landed (or superseded), 1
// not, 2 for a usage error.
//
//   node deploy/argocd/wait.mjs

import { appendFileSync } from "node:fs";

const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?$/;

/** SemVer's order of two versions (-1, 0, 1); null where either is none. */
export function compare(a, b) {
  const pa = SEMVER.exec(a ?? "");
  const pb = SEMVER.exec(b ?? "");
  if (!pa || !pb) return null;
  for (let i = 1; i <= 3; i++) {
    const d = Number(pa[i]) - Number(pb[i]);
    if (d) return Math.sign(d);
  }
  if (!pa[4] || !pb[4]) return pa[4] ? -1 : pb[4] ? 1 : 0;
  const xa = pa[4].split(".");
  const xb = pb[4].split(".");
  for (let i = 0; i < Math.max(xa.length, xb.length); i++) {
    if (xa[i] === undefined) return -1;
    if (xb[i] === undefined) return 1;
    const na = /^\d+$/.test(xa[i]);
    const nb = /^\d+$/.test(xb[i]);
    if (na && nb) {
      const d = Number(xa[i]) - Number(xb[i]);
      if (d) return Math.sign(d);
    } else if (na !== nb) {
      return na ? -1 : 1;
    } else if (xa[i] !== xb[i]) {
      return xa[i] < xb[i] ? -1 : 1;
    }
  }
  return 0;
}

/** What an application says, read for the wait: the chart's revision, the images, its states, its operation. */
export function read(app) {
  const sources = app?.spec?.sources ?? (app?.spec?.source ? [app.spec.source] : []);
  const at = Math.max(
    0,
    sources.findIndex((s) => s?.chart),
  );
  const status = app?.status ?? {};
  const revision = status.sync?.revisions?.[at] ?? status.sync?.revision ?? "";
  const op = status.operationState;
  return {
    revision,
    images: status.summary?.images ?? [],
    sync: status.sync?.status ?? "Unknown",
    health: status.health?.status ?? "Unknown",
    phase: op?.phase ?? "",
    opRevision:
      op?.syncResult?.revisions?.[at] ?? op?.syncResult?.revision ?? op?.operation?.sync?.revisions?.[at] ?? "",
    retries: op?.retryCount ?? 0,
    retryLimit: app?.spec?.syncPolicy?.retry?.limit ?? 0,
  };
}

/** The images a Deployment among an application's managed resources runs (their live state). */
export function liveImages(managed) {
  const out = [];
  for (const item of managed?.items ?? []) {
    if (item?.kind !== "Deployment" || !item.liveState) continue;
    let live;
    try {
      live = JSON.parse(item.liveState);
    } catch {
      continue;
    }
    for (const c of live?.spec?.template?.spec?.containers ?? []) {
      if (c?.image) out.push(c.image);
    }
  }
  return out;
}

/**
 * One look's verdict: "landed", "superseded", "degraded", "sync failed", "waiting" -- or "at version" (synced and
 * healthy at the run's version: its images, the summary's or the live Deployment's, decide).
 */
export function verdict(s, version, digest) {
  const synced = s.sync === "Synced" && s.health === "Healthy" && s.phase !== "Running" && s.phase !== "Terminating";
  if (s.revision === version && synced) {
    if (!s.images.length) return "at version";
    return s.images.some((i) => i.endsWith(`@${digest}`)) ? "landed" : "waiting";
  }
  if (synced && compare(s.revision, version) === 1) return "superseded";
  if (s.revision === version && s.health === "Degraded") return "degraded";
  if ((s.phase === "Failed" || s.phase === "Error") && s.opRevision === version && s.retries >= s.retryLimit) {
    return "sync failed";
  }
  return "waiting";
}

/** `1 min 40 s`, `40 s`. */
export function took(ms) {
  const s = Math.round(ms / 1000);
  return s >= 60 ? `${Math.floor(s / 60)} min ${s % 60} s` : `${s} s`;
}

/** How long a Degraded health at this version is borne before the run is red. */
const DEGRADED_MS = 120_000;

/**
 * The wait. `o`: server, app, token, accessId, accessSecret, version, digest, env, limitMs,
 * intervalMs; `io`: fetch, now, sleep, log (each line printed). Returns { ok, line }.
 */
export async function wait(o, io = {}) {
  const fetchFn = io.fetch ?? fetch;
  const now = io.now ?? (() => Date.now());
  const sleep = io.sleep ?? ((ms) => new Promise((r) => setTimeout(r, ms)));
  const log = io.log ?? ((l) => console.log(l));
  const headers = { Authorization: `Bearer ${o.token}`, Accept: "application/json" };
  if (o.accessId && o.accessSecret) {
    headers["CF-Access-Client-Id"] = o.accessId;
    headers["CF-Access-Client-Secret"] = o.accessSecret;
  }
  const where = `${o.server.replace(/\/+$/, "")}/api/v1/applications/${encodeURIComponent(o.app)}`;
  const t0 = now();
  const see = `see Argo CD's application ${o.app}`;
  const red = (cls, s) =>
    `gateway not landed in ${o.env}: ${cls}${s ? ` (sync ${s.sync}, health ${s.health}${s.revision ? `, at ${s.revision}` : ""})` : ""}, ${took(now() - t0)} -- ${see}`;
  let last = null;
  let said = "";
  let degradedSince = null;
  let refresh = true;
  for (;;) {
    let answer;
    try {
      const r = await fetchFn(refresh ? `${where}?refresh=normal` : where, {
        headers,
        redirect: "manual",
        signal: AbortSignal.timeout(refresh ? 60_000 : 20_000),
      });
      answer = { status: r.status, body: r.status === 200 ? await r.json() : null };
    } catch {
      answer = { status: 0, body: null };
    }
    if (answer.status === 200) refresh = false;
    if ([301, 302, 303, 307, 308, 401, 403].includes(answer.status)) {
      return { ok: false, line: red("refused") };
    }
    if (answer.status === 404) return { ok: false, line: red("no such application") };
    if (answer.status === 200) {
      const s = read(answer.body);
      last = s;
      const state = `sync ${s.sync}, health ${s.health}${s.revision ? `, at ${s.revision}` : ""}`;
      if (state !== said) {
        log(`${o.env}: ${state} (${took(now() - t0)})`);
        said = state;
      }
      let v = verdict(s, o.version, o.digest);
      if (v === "at version") {
        // the live Deployment's images (the summary lists none): the run's digest among them, or still waiting
        try {
          const r = await fetchFn(`${where}/managed-resources`, {
            headers,
            redirect: "manual",
            signal: AbortSignal.timeout(20_000),
          });
          const images = r.status === 200 ? liveImages(await r.json()) : [];
          v = images.some((i) => i.endsWith(`@${o.digest}`)) ? "landed" : "waiting";
        } catch {
          v = "waiting";
        }
      }
      if (v === "landed") {
        return { ok: true, line: `gateway landed in ${o.env}: ${o.version}, ${o.digest}, ${took(now() - t0)}` };
      }
      if (v === "superseded") {
        return {
          ok: true,
          line: `gateway in ${o.env}: ${o.version} superseded by ${s.revision} (synced, healthy), ${took(now() - t0)}`,
        };
      }
      if (v === "sync failed") return { ok: false, line: red("sync failed", s) };
      if (v === "degraded") {
        degradedSince ??= now();
        if (now() - degradedSince >= DEGRADED_MS) return { ok: false, line: red("degraded", s) };
      } else {
        degradedSince = null;
      }
    }
    if (now() - t0 >= o.limitMs) {
      return { ok: false, line: red(last ? "timeout" : "unreachable", last) };
    }
    await sleep(Math.min(o.intervalMs, Math.max(0, o.limitMs - (now() - t0))));
  }
}

/** The wait's options from the environment; an error names what is missing (never a value). */
export function options(env) {
  const need = ["NGFXE_ARGOCD", "NGFXE_ARGOCD_APP", "ARGOCD_TOKEN", "VERSION", "DIGEST"];
  const missing = need.filter((k) => !env[k]);
  if (missing.length) throw new Error(`wait: no ${missing.join(", ")}`);
  if (!SEMVER.test(env.VERSION)) throw new Error("wait: VERSION is no SemVer version");
  if (!/^sha256:[0-9a-f]{64}$/.test(env.DIGEST)) throw new Error("wait: DIGEST is no sha256 digest");
  const seconds = (k, d) => {
    const n = Number(env[k] ?? d);
    if (!Number.isFinite(n) || n <= 0) throw new Error(`wait: ${k} is no number of seconds`);
    return n * 1000;
  };
  return {
    server: env.NGFXE_ARGOCD,
    app: env.NGFXE_ARGOCD_APP,
    token: env.ARGOCD_TOKEN,
    accessId: env.ARGOCD_ACCESS_ID || "",
    accessSecret: env.ARGOCD_ACCESS_SECRET || "",
    version: env.VERSION,
    digest: env.DIGEST,
    env: env.ENVIRONMENT || "its environment",
    limitMs: seconds("LIMIT", 600),
    intervalMs: seconds("INTERVAL", 10),
  };
}

export async function main(env = process.env) {
  let o;
  try {
    o = options(env);
  } catch (e) {
    console.error(e.message);
    return 2;
  }
  const { ok, line } = await wait(o);
  (ok ? console.log : console.error)(line);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, `${line}\n`);
  return ok ? 0 : 1;
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/argocd/wait.mjs")) {
  process.exitCode = await main();
}
