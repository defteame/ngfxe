// SPDX-License-Identifier: MPL-2.0
//
// The release's app guard, run in release's `plan`: it finds dev's build of this commit's app (built, deployed and
// still kept) or stops the release. Prod gets what dev ran; a release never builds the app from its tag.
//
// The walk goes through dev's newest runs on main (`LIMIT`, one page of the API's), newest first, each with its
// commit's verdict: `same` (this commit, or one it descends from with no app change since: `xtask affected --base`),
// `changed` (the app changed since it) or `other` (a commit this one does not descend from). A run of another app is
// passed over, as is one whose `app-build` was skipped (dev builds the app only when it changed, so a tagged
// gateway-only commit after an app change finds the run that built that app). The first run of this app whose
// `app-build` ran decides, and every stop says what to do:
//
// - `app-build` still running: "dev is still building this app": let it end, then run the release again;
// - `app-build` not a success: "dev did not build this app": fix main, let dev deploy it, then tag that commit (the
//   tagged commit's own failed build stops even where an older run of the same app succeeded);
// - `app deploy` not a success (failed, skipped, missing): "dev did not deploy this app": the same;
// - the `app-build` artifact expired (kept 90 days) or gone: "dev's build of this app has expired": re-run dev with
//   `app: rebuild` (it builds and deploys main's head), then tag main's head;
// - otherwise the run is taken: its id is the plan's `app-run`, whose artifact `app from dev` downloads.
//
// A walk that reaches its bound with no build of this app stops with the re-run's advice too. The log lists each run
// considered (its commit, its verdict, why it was taken or passed over), so a stop explains itself.
//
// The workflow gathers what the walk reads into one folder with `gh api` (nothing here holds a token or uses the
// network): `runs.json` (dev.yml's runs on main), `commits.txt` (each run's commit and verdict, a line each), and for
// each run of this app `jobs-<id>.json` and `artifacts-<id>.json`. Plain Node, nothing installed. Exit 0 when the
// app's build is found (or none is wanted), 1 with the stop, 2 for a usage error.
//
//   node deploy/release/dev-build.mjs shas --dir DIR                    the runs' commits, newest first, once each
//   node deploy/release/dev-build.mjs candidates --dir DIR              the runs of this app (`same`), newest first
//   node deploy/release/dev-build.mjs choose --dir DIR --sha SHA --needed true|false [--output FILE]

import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** The walk's bound: dev's newest runs on main, one page of the API's. */
export const LIMIT = 100;

/** The way through a failed or undeployed build. */
export const FIX_MAIN = "fix main and let dev deploy it, then tag that commit";

/** The way through an expired build, or none found. */
export const REBUILD = "re-run dev with app: rebuild (it builds and deploys main's head), then tag main's head";

/** The verdicts' words in the walk's log. */
const VERDICT = {
  same: "the app unchanged from it",
  changed: "the app changed since it",
  other: "not a commit this one descends from",
};

/** The runs, newest first, within the bound. */
function walked(runs, limit) {
  return [...runs]
    .sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)) || b.id - a.id)
    .slice(0, limit);
}

/** A job of a run's by its name (the latest attempt's: the API lists one each). */
const jobNamed = (jobs, name) => (jobs ?? []).find((j) => j.name === name) ?? null;

/** A job's state in a word: its conclusion once it ended, else its status. */
const state = (job) => (job === null ? "none" : job.status === "completed" ? job.conclusion : job.status);

/**
 * The walk (the module's head): `runs` (dev's, as the API lists them), `verdicts` (commit → same|changed|other), `jobs`
 * and `artifacts` (run id → the API's lists), `sha` (this commit), `needed` (whether the release ships the app or the
 * desktop programs, which carry it). `{ run, stop, log }`: the run taken (or null), the stop's words (or null), the
 * walk's lines.
 */
export function choose({ runs, verdicts, jobs, artifacts, sha, needed, limit = LIMIT }) {
  const log = [];
  if (!needed) {
    log.push("the release ships neither the app nor the desktop programs: no build of dev's wanted");
    return { run: null, stop: null, log };
  }
  const list = walked(runs, limit);
  log.push(`dev's newest ${list.length} runs on main (at most ${limit}), newest first, for ${sha.slice(0, 9)}'s app:`);
  for (const r of list) {
    const verdict = verdicts.get(r.head_sha) ?? "other";
    const head = `run ${r.id} (${r.event}, ${r.head_sha.slice(0, 9)}, ${r.created_at}): ${VERDICT[verdict]}`;
    if (verdict !== "same") {
      log.push(`${head}; passed over`);
      continue;
    }
    const own = jobs.get(r.id);
    const build = jobNamed(own, "app-build");
    const built = state(build);
    if (build === null || built === "skipped") {
      log.push(`${head}; app-build ${built} (the app unchanged since dev's last app deploy); passed over`);
      continue;
    }
    const at = r.html_url;
    if (build.status !== "completed") {
      log.push(`${head}; app-build ${built}: stops`);
      return {
        run: null,
        stop: `dev is still building this app: ${at} (app-build: ${built}) -- let it end, then run the release again`,
        log,
      };
    }
    if (built !== "success") {
      log.push(`${head}; app-build ${built}: stops`);
      return { run: null, stop: `dev did not build this app: ${at} (app-build: ${built}) -- ${FIX_MAIN}`, log };
    }
    const deployed = state(jobNamed(own, "app deploy"));
    if (deployed !== "success") {
      log.push(`${head}; app-build success, app deploy ${deployed}: stops`);
      return { run: null, stop: `dev did not deploy this app: ${at} (app deploy: ${deployed}) -- ${FIX_MAIN}`, log };
    }
    const kept = (artifacts.get(r.id) ?? []).find((a) => a.name === "app-build") ?? null;
    if (kept === null || kept.expired) {
      log.push(
        `${head}; app-build success, app deploy success, its artifact ${kept === null ? "gone" : "expired"}: stops`,
      );
      return { run: null, stop: `dev's build of this app has expired: ${at} -- ${REBUILD}`, log };
    }
    log.push(`${head}; app-build success, app deploy success, its artifact kept: taken`);
    return { run: r.id, stop: null, log };
  }
  return {
    run: null,
    stop: `dev did not build this app: none of dev's newest ${list.length} runs on main built ${sha.slice(0, 9)}'s app -- ${REBUILD}`,
    log,
  };
}

/** A JSON file of the folder's, or `fallback` where there is none. */
function json(dir, name, fallback) {
  const p = join(dir, name);
  return existsSync(p) ? JSON.parse(readFileSync(p, "utf8")) : fallback;
}

/** What the workflow gathered into `dir` (the module's head), as `choose` reads it. */
export function gathered(dir) {
  const runs = json(dir, "runs.json", { workflow_runs: [] }).workflow_runs ?? [];
  const verdicts = new Map();
  const commits = join(dir, "commits.txt");
  if (existsSync(commits)) {
    for (const line of readFileSync(commits, "utf8").split(/\r?\n/)) {
      const [sha, verdict] = line.trim().split(/\s+/);
      if (sha && verdict) verdicts.set(sha, verdict);
    }
  }
  const jobs = new Map();
  const artifacts = new Map();
  for (const r of runs) {
    const j = json(dir, `jobs-${r.id}.json`, null);
    if (j !== null) jobs.set(r.id, j.jobs ?? []);
    const a = json(dir, `artifacts-${r.id}.json`, null);
    if (a !== null) artifacts.set(r.id, a.artifacts ?? []);
  }
  return { runs, verdicts, jobs, artifacts };
}

/** The command line (the module's head): `[code, out lines, error lines]`. */
export function main(argv) {
  const usage = [
    2,
    [],
    [
      "usage: node deploy/release/dev-build.mjs shas|candidates|choose --dir DIR [--sha SHA --needed true|false] [--output FILE]",
    ],
  ];
  const [what, ...rest] = argv;
  const opts = {};
  for (let i = 0; i < rest.length; i += 2) {
    if (!["--dir", "--sha", "--needed", "--output"].includes(rest[i]) || rest[i + 1] === undefined) return usage;
    opts[rest[i]] = rest[i + 1];
  }
  const dir = opts["--dir"];
  if (!dir) return usage;
  const g = gathered(dir);
  if (what === "shas") {
    return [0, [...new Set(walked(g.runs, LIMIT).map((r) => r.head_sha))], []];
  }
  if (what === "candidates") {
    return [
      0,
      walked(g.runs, LIMIT)
        .filter((r) => g.verdicts.get(r.head_sha) === "same")
        .map((r) => String(r.id)),
      [],
    ];
  }
  if (what !== "choose" || !opts["--sha"] || !["true", "false"].includes(opts["--needed"])) return usage;
  const got = choose({ ...g, sha: opts["--sha"], needed: opts["--needed"] === "true" });
  if (got.stop !== null) return [1, got.log, [`::error::${got.stop}`]];
  if (opts["--output"]) appendFileSync(opts["--output"], `run=${got.run ?? ""}\n`);
  return [
    0,
    [
      ...got.log,
      got.run === null ? "no build of dev's wanted" : `dev's run ${got.run}: its app-build is the release's`,
    ],
    [],
  ];
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/release/dev-build.mjs")) {
  const [code, out, err] = main(process.argv.slice(2));
  for (const l of out) console.log(l);
  for (const l of err) console.error(l);
  process.exit(code);
}
