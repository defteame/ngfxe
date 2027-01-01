// SPDX-License-Identifier: MPL-2.0
//
// Whether a commit's runs on `main` are green, asked by site.yml before the landing page goes to prod on its own: that
// page was never in a release, so dev must have built and deployed the commit first, and nothing else that ran for it
// may have failed.
//
//   node deploy/release/main-green.mjs RUNS SHA
//
// RUNS is a file, GitHub's answer for the commit's runs started by pushes to main
// (`actions/runs?head_sha=SHA&branch=main&event=push`). Green is: dev.yml's run is there and succeeded, and every other
// run there succeeded or was skipped. Each run is a line on the output; what is not green is named on the errors, with
// the way on, and the exit code is 1 (2 for arguments or a file it cannot read).

import { readFileSync } from "node:fs";

export const DEV = ".github/workflows/dev.yml";
const USAGE = "usage: node deploy/release/main-green.mjs RUNS SHA";

/** The runs of `sha` on main out of GitHub's answer: each one's workflow file (without the ref it may carry), its
 *  state (`success`, `failure`, `in_progress`, …) and its page. */
export function runsOf(answer, sha) {
  return answer.workflow_runs
    .filter((r) => r.head_sha === sha && r.head_branch === "main" && r.event === "push")
    .map((r) => ({
      file: r.path.split("@")[0],
      state: r.status === "completed" ? (r.conclusion ?? "no conclusion") : r.status,
      done: r.status === "completed",
      page: r.html_url,
    }));
}

/** What keeps the commit's runs from being green, each in words; nothing where they are. */
export function notGreen(runs) {
  const why = [];
  if (!runs.some((r) => r.file === DEV)) {
    why.push("dev has no run of this commit: tag the head of a push to main, which dev builds and deploys");
  }
  for (const r of runs) {
    if (r.state === "success" || (r.state === "skipped" && r.file !== DEV)) continue;
    if (!r.done) {
      why.push(`${r.file} still goes (${r.state}): once it is green, run this workflow's failed job again: ${r.page}`);
    } else if (r.state === "cancelled" && r.file === DEV) {
      why.push(`${r.file} was cancelled, as a newer push took its place: tag that push's head instead: ${r.page}`);
    } else {
      why.push(`${r.file} is not green (${r.state}): ${r.page}`);
    }
  }
  return why;
}

/** The command: its exit code. */
export function main(argv, { say = console.log, complain = console.error } = {}) {
  const [file, sha] = argv;
  if (argv.length !== 2 || !/^[0-9a-f]{40}$/.test(sha)) {
    complain(USAGE);
    return 2;
  }
  let runs;
  try {
    runs = runsOf(JSON.parse(readFileSync(file, "utf8")), sha);
  } catch (e) {
    complain(`${file}: not GitHub's answer for a commit's runs: ${e.message}`);
    return 2;
  }
  for (const r of runs) say(`${r.file}: ${r.state}`);
  const why = notGreen(runs);
  for (const w of why) complain(w);
  if (why.length === 0) say(`${sha}: green on main, dev among them`);
  return why.length === 0 ? 0 : 1;
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/release/main-green.mjs")) {
  process.exitCode = main(process.argv.slice(2));
}
