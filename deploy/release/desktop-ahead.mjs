// SPDX-License-Identifier: MPL-2.0
//
// The desktop programs built ahead of a release's tag, run in release's `desktop-ahead`: it finds the run of desktop.yml
// that built them on main, waits for it where it still goes, and takes its files. The release builds the programs
// itself (its `desktop`) wherever this takes none, so this never stops one: it ends green whatever it finds, and says
// each check in words.
//
// Taken only where all of this holds, else passed over:
//
// - the run: this repository's own, of `.github/workflows/desktop.yml`, started by hand on `main`, its commit the
//   tag's (so the workflow and the sources it ran are the tag's too), ended green;
// - its job `desktop`, the one of that name, green. In its own log one line (`LINE`), and only one, names the commit,
//   the version, the app build's SHA-256 (the one this release ships, `dev-build.mjs`'s) and its files' SHA-256. An
//   artifact names its run, not its job, and any job of a run can replace one; none can write another's log;
// - its artifact `desktop`, the one of that name, still kept, and downloaded: the files a release attaches, each and
//   no other, together of the SHA-256 the log named (`treeSha256`, the sum .github/scripts/tree-sha256.sh gives).
//
// A run of this commit that hasn't ended is waited for (`--wait` minutes at most): a build started now would end later.
// A failure of GitHub's is asked again, then passed over.
//
//   node deploy/release/desktop-ahead.mjs --repo OWNER/NAME --sha SHA --version V --app SHA256 --files "NAME NAME"
//        --dir DIR [--wait MINUTES] [--output FILE]
//
// `gh` answers for GitHub (its token `GH_TOKEN`, `actions: read`; by hand, one's own). DIR is made anew and holds the
// files where they are taken; `sha256=` and `run=` go to FILE, empty where none were. By hand, before a tag, the same
// line with `--wait 0` says whether the release will take them. Exit 0, or 2 for a usage error. Plain Node.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";

/** The workflow that builds them, its job, and that job's artifact. */
export const WORKFLOW = ".github/workflows/desktop.yml";
export const JOB = "desktop";
export const ARTIFACT = "desktop";

/** What that job says of its files in its log: the commit, the version, the app build's SHA-256, the files'. */
export const LINE =
  /^(?:\S+Z )?desktop: built ahead, commit ([0-9a-f]{40}), version (\S+), app ([0-9a-f]{64}), files ([0-9a-f]{64})$/;

/** The terminal colour codes a runner's log holds. */
// eslint-disable-next-line no-control-regex -- each of them begins with the escape character
const COLOURS = /\u001b\[[0-9;]*m/g;

/** How long between two looks at a run that still goes, how often a call that failed is made, and how long one may take. */
const PAUSE_S = 30;
const TRIES = 3;
const CALL_MS = 2 * 60_000;
const DOWNLOAD_MS = 10 * 60_000;

/** `gh` run with `args`: its output. One that hangs is ended, a failure like another. */
const runGh = (args) =>
  execFileSync("gh", args, {
    encoding: "utf8",
    maxBuffer: 1 << 29,
    timeout: args[0] === "run" ? DOWNLOAD_MS : CALL_MS,
    killSignal: "SIGKILL",
  });

/** Why a run is not of this commit's programs, in words; `null` where it is. */
export function foreign(run, { repo, sha }) {
  // the API gives the path alone, or with the ref it was read at (`…/desktop.yml@refs/heads/main`)
  const path = String(run.path ?? "").split("@")[0];
  if (path !== WORKFLOW) return `it is a run of ${path || "no workflow"}`;
  if (run.repository?.full_name !== repo || run.head_repository?.full_name !== repo)
    return "it is another repository's";
  if (run.event !== "workflow_dispatch") return `it was started by ${run.event}`;
  if (run.head_branch !== "main") return `it is of ${run.head_branch}, not of main`;
  if (run.head_sha !== sha) return `it is of another commit, ${String(run.head_sha).slice(0, 9)}`;
  return null;
}

/** What a job's log says of its files: `{ commit, version, app, files }`, or `{ why }`; none said throws. */
export function said(log) {
  const lines = log
    .split("\n")
    .map((l) =>
      l
        .replace(/\r$/, "")
        .replace(COLOURS, "")
        .replace(/^\uFEFF/, ""),
    )
    .map((l) => LINE.exec(l))
    .filter((m) => m !== null);
  // a log read a moment too early is not whole: asked again
  if (lines.length === 0) throw new Error("its log names no files");
  if (lines.length !== 1) return { why: `its log names its files ${lines.length} times, not once` };
  const [, commit, version, app, files] = lines[0];
  return { commit, version, app, files };
}

/** A folder's files, one level deep, by one SHA-256: .github/scripts/tree-sha256.sh's. */
export function treeSha256(dir) {
  const names = readdirSync(dir).filter((n) => !n.startsWith("."));
  names.sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const all = createHash("sha256");
  for (const n of names) {
    const one = createHash("sha256")
      .update(readFileSync(join(dir, n)))
      .digest("hex");
    all.update(`${one} *./${n}\n`);
  }
  return all.digest("hex");
}

/**
 * GitHub, as this asks it: `runs()`, `jobs(run)`, `log(job)`, `artifacts(run)`, and `download(run, dir)`, a run's
 * artifact into a folder. `gh` runs the command and gives its output.
 */
export function github(repo, gh = runGh) {
  const api = (path) => JSON.parse(gh(["api", `repos/${repo}/actions/${path}`]));
  const file = WORKFLOW.split("/").at(-1);
  return {
    runs: () => api(`workflows/${file}/runs?branch=main&event=workflow_dispatch&per_page=50`).workflow_runs ?? [],
    jobs: (run) => api(`runs/${run}/jobs?per_page=100`).jobs ?? [],
    log: (job) => gh(["api", "--allow-escape-sequences", `repos/${repo}/actions/jobs/${job}/logs`]),
    artifacts: (run) => api(`runs/${run}/artifacts?per_page=100`).artifacts ?? [],
    download: (run, dir) => gh(["run", "download", String(run), "--repo", repo, "--name", ARTIFACT, "--dir", dir]),
  };
}

/**
 * A run of this commit's that ended green: its files taken into `dir` (`{ sha256 }`), or why not (`{ why }`). It throws
 * where GitHub gives nothing, or not yet all.
 */
export function take(run, want, dir, hub) {
  const jobs = hub.jobs(run.id).filter((j) => j.name === JOB);
  if (jobs.length !== 1) return { why: `it has ${jobs.length} jobs named ${JOB}, not one` };
  if (jobs[0].conclusion !== "success") return { why: `its job ${JOB} ended ${jobs[0].conclusion}` };
  const got = said(hub.log(jobs[0].id));
  if (got.why) return got;
  if (got.commit !== want.sha) return { why: `its files are of ${got.commit.slice(0, 9)}` };
  if (got.version !== want.version) return { why: `its programs are ${got.version}, this release is ${want.version}` };
  if (got.app !== want.app) return { why: `it carries another app build, SHA-256 ${got.app}, not ${want.app}` };
  const kept = hub.artifacts(run.id).filter((a) => a.name === ARTIFACT);
  if (kept.length === 0) throw new Error("it lists no artifact of its programs");
  if (kept.length !== 1) return { why: `it has ${kept.length} artifacts named ${ARTIFACT}, not one` };
  if (kept[0].expired) return { why: "its artifact has expired" };
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  hub.download(run.id, dir);
  const names = readdirSync(dir).sort();
  const files = [...want.files].sort();
  if (names.join("\n") !== files.join("\n")) return { why: `it holds ${names.join(", ")}, not ${files.join(", ")}` };
  const sum = treeSha256(dir);
  if (sum !== got.files)
    return { why: `its files are not those its job made: SHA-256 ${sum}, that job's ${got.files}` };
  return { sha256: sum };
}

/** `f`, called again where it throws; `null` with its last words said where it always does. */
async function patient(f, what, { say, sleep }) {
  for (let i = 1; ; i++) {
    try {
      return f();
    } catch (e) {
      const words = String(e?.stderr || e?.message || e)
        .trim()
        .split("\n")[0];
      say(`${what}: ${words}`);
      if (i === TRIES) return null;
      await sleep(PAUSE_S);
    }
  }
}

/**
 * The whole look (the module's head): `{ run, sha256 }` of the files taken into `dir`, or `null`. `want` is the
 * release's `{ repo, sha, version, app, files }`, `wait` the minutes a run that still goes is waited for.
 */
export async function ahead(want, dir, { hub, wait, say, sleep, now = Date.now }) {
  const until = now() + wait * 60_000;
  const over = new Set();
  const pass = (run, why) => {
    if (!over.has(run.id)) say(`run ${run.id} (${run.created_at}, ${run.html_url}): ${why}; passed over`);
    over.add(run.id);
  };
  let told = "";
  for (;;) {
    const runs = await patient(() => hub.runs(), "the runs of desktop.yml", { say, sleep });
    if (runs === null) return null;
    let going = null;
    for (const run of [...runs].sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)))) {
      if (over.has(run.id)) continue;
      const not = foreign(run, want);
      if (not !== null) {
        pass(run, not);
      } else if (run.status !== "completed" || !run.conclusion) {
        going ??= run;
      } else if (run.conclusion !== "success") {
        pass(run, `it ended ${run.conclusion}`);
      } else {
        const got = await patient(() => take(run, want, dir, hub), `run ${run.id}`, { say, sleep });
        if (got?.sha256) {
          say(`run ${run.id} (${run.html_url}): this commit's programs, version ${want.version}: taken`);
          return { run: run.id, sha256: got.sha256 };
        }
        pass(run, got?.why ?? "GitHub did not give its files");
      }
    }
    if (going === null) return null;
    if (now() >= until) {
      say(`run ${going.id} (${going.html_url}) still goes (${going.status}); waited ${wait} minutes`);
      return null;
    }
    if (told !== going.status) say(`run ${going.id} (${going.html_url}) still goes (${going.status}): waited for`);
    told = going.status;
    await sleep(PAUSE_S);
  }
}

/** The command line (the module's head): its exit code. */
export async function main(argv, { hub, say = console.log, sleep } = {}) {
  const known = ["--repo", "--sha", "--version", "--app", "--files", "--dir", "--wait", "--output"];
  const opts = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!known.includes(argv[i]) || argv[i + 1] === undefined) opts.bad = true;
    opts[argv[i]] = argv[i + 1];
  }
  const files = (opts["--files"] ?? "").split(/\s+/).filter(Boolean);
  const wait = Number(opts["--wait"] ?? "0");
  if (
    opts.bad ||
    !opts["--repo"] ||
    !/^[0-9a-f]{40}$/.test(opts["--sha"] ?? "") ||
    !opts["--version"] ||
    !/^[0-9a-f]{64}$/.test(opts["--app"] ?? "") ||
    files.length === 0 ||
    !opts["--dir"] ||
    !(wait >= 0)
  ) {
    say(
      `usage: node deploy/release/desktop-ahead.mjs ${known.slice(0, 6).join(" … ")} … [--wait MINUTES] [--output FILE]`,
    );
    return 2;
  }
  const dir = opts["--dir"];
  const want = { repo: opts["--repo"], sha: opts["--sha"], version: opts["--version"], app: opts["--app"], files };
  say(`the desktop programs ${want.version} of ${want.sha.slice(0, 9)}, built ahead of the tag:`);
  let got = null;
  try {
    got = await ahead(want, dir, {
      hub: hub ?? github(want.repo),
      wait,
      say,
      sleep: sleep ?? ((s) => new Promise((done) => setTimeout(done, s * 1000))),
    });
  } catch (e) {
    say(`stopped by ${e?.stack ?? e}`);
  }
  if (got === null) rmSync(dir, { recursive: true, force: true });
  if (opts["--output"]) appendFileSync(opts["--output"], `run=${got?.run ?? ""}\nsha256=${got?.sha256 ?? ""}\n`);
  say(
    got === null
      ? "none to take: the release builds the desktop programs itself"
      : `the release takes the files of run ${got.run}: SHA-256 ${got.sha256}`,
  );
  return 0;
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/release/desktop-ahead.mjs")) {
  process.exitCode = await main(process.argv.slice(2));
}
