// SPDX-License-Identifier: MPL-2.0
//
// The bump's commit: run by the only job of the `bump` workflow that may write ngfxe's main (contents: write, its own
// token), from the commit the workflow runs, after the job that holds no write moved the submodule to its new commit,
// checked it and handed the change over as a patch. It checks the patch is only a bump, then commits it:
//
// - the submodule named (SATELLITE: ngfxe-assets) moves to COMMIT (its gitlink, mode 160000), and no other gitlink
//   moves;
// - nothing under .github/, .githooks/ or deploy/ changes (what runs ngfxe's workflows and deployments is never a
//   bump's), and no path leaves the tree;
// - on the very main the regeneration ran on (--base, the run's commit): one commit, "modules: <satellite> at <short
//   id>", by GitHub Actions' bot, pushed fast-forward only. If main moved meanwhile (before the commit or its push):
//   exit 3 and nothing pushed; the workflow asks for the bump again, to regenerate on the newer main.
//
// Plain Node and git, nothing installed. Exit 0 committed and pushed (or nothing to commit), 1 refused, 2 usage, 3
// main moved.
//
//   node deploy/bump/commit.mjs --satellite NAME --commit SHA --patch FILE [--base SHA] [--remote origin] [--branch main]

import { execFileSync, spawnSync } from "node:child_process";
import { parseArgs } from "node:util";

export const SATELLITES = ["ngfxe-assets"];
const FORBIDDEN = [".github/", ".githooks/", "deploy/"];

function git(args, opts = {}) {
  return execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts }).trim();
}

/** The paths a patch changes (`git apply --numstat`): each changed path once. */
export function patchPaths(patch, cwd) {
  const out = git(["apply", "--numstat", "-z", patch], { cwd });
  return out
    .split("\0")
    .map((l) => l.split("\t").at(-1))
    .filter(Boolean);
}

/** Why a bump's patch may not be committed, or null. */
export function refusal(satellite, commit, paths) {
  if (!SATELLITES.includes(satellite)) return `${satellite}: no submodule of ngfxe's`;
  if (!/^[0-9a-f]{40}$/.test(commit)) return "the commit is no full commit id";
  const own = `modules/${satellite}`;
  if (!paths.includes(own)) return `the patch does not move ${own}`;
  for (const p of paths) {
    if (p.startsWith("/") || p.split("/").includes("..")) return `${p}: outside the tree`;
    if (FORBIDDEN.some((f) => p.startsWith(f))) return `${p}: a bump changes no workflow, hook or deployment`;
    if (p.startsWith("modules/") && p !== own) return `${p}: another submodule`;
  }
  return null;
}

/** The bump committed and pushed (module notes): [exit code, line]. */
export function main(argv, cwd = process.cwd()) {
  const names = ["satellite", "commit", "patch", "base", "remote", "branch"];
  let values;
  try {
    const options = Object.fromEntries(names.map((n) => [n, { type: "string" }]));
    ({ values } = parseArgs({ args: argv, options, strict: true }));
  } catch {
    values = {};
  }
  const { satellite, commit, patch, base } = values;
  const remote = values.remote ?? "origin";
  const branch = values.branch ?? "main";
  if (!satellite || !commit || !patch) {
    return [
      2,
      "usage: node deploy/bump/commit.mjs --satellite NAME --commit SHA --patch FILE [--remote R] [--branch B]",
    ];
  }
  if (base && git(["rev-parse", "HEAD"], { cwd }) !== base) {
    return [3, `bump: ${branch} moved since the bump began -- not committed; asked again`];
  }
  let paths;
  try {
    paths = patchPaths(patch, cwd);
  } catch {
    return [1, "bump: refused -- the patch does not read"];
  }
  if (paths.length === 0) return [0, `bump: ${satellite} at ${commit.slice(0, 12)} -- nothing to change`];
  const why = refusal(satellite, commit, paths);
  if (why) return [1, `bump: refused -- ${why}`];
  const applied = spawnSync("git", ["apply", "--index", patch], { cwd, encoding: "utf8" });
  if (applied.status !== 0) return [1, "bump: refused -- the patch does not apply to main"];
  const link = git(["ls-files", "-s", `modules/${satellite}`], { cwd }).split(/\s+/);
  if (link[0] !== "160000" || link[1] !== commit) {
    git(["reset", "-q", "--hard"], { cwd });
    return [1, `bump: refused -- modules/${satellite} would not stand at ${commit.slice(0, 12)}`];
  }
  const name = "github-actions[bot]";
  const email = "41898282+github-actions[bot]@users.noreply.github.com";
  git(
    [
      "-c",
      `user.name=${name}`,
      "-c",
      `user.email=${email}`,
      "commit",
      "-q",
      "-m",
      `modules: ${satellite} at ${commit.slice(0, 12)}`,
    ],
    { cwd },
  );
  const pushed = spawnSync("git", ["push", "-q", remote, `HEAD:refs/heads/${branch}`], { cwd, encoding: "utf8" });
  if (pushed.status !== 0) {
    return [3, `bump: ${branch} moved since the bump began -- not pushed; asked again`];
  }
  return [
    0,
    `bump: modules: ${satellite} at ${commit.slice(0, 12)} -- committed to ${branch} (${git(["rev-parse", "--short=12", "HEAD"], { cwd })})`,
  ];
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/bump/commit.mjs")) {
  const [code, line] = main(process.argv.slice(2));
  (code === 0 ? console.log : console.error)(line);
  process.exit(code);
}
