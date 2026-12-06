// SPDX-License-Identifier: MPL-2.0
//
// The publish step's guard: run in the short job of a workflow that may write ngfxe's packages (its image, its chart),
// before anything is pushed, from the commit the workflow runs, never from what a build job made. It holds a version
// to the run that pushes it, so only the release workflow's run on a maintainer's `v*` tag can publish what a
// deployment's "newest release" rule (`>=0.0.0`) would take:
//
// - a version with no pre-release (a release, `X.Y.Z`) only from the release workflow's run of its own tag: GITHUB_REF
//   `refs/tags/vX.Y.Z`, GITHUB_WORKFLOW_REF `<repository>/.github/workflows/release.yml@refs/tags/vX.Y.Z`;
// - a version with a pre-release (a build of main, `X.Y.Z-dev.N`) only from a run of `main`, never from a tag's run;
// - with --chart FILE, the packaged chart's own version and app version are that version (helm pushes a chart under
//   its own, not under its file's name).
//
// The version is `cargo xtask release version`'s, handed over by the workflow (never typed into one). Plain Node,
// nothing installed, so the job that holds the write runs no build tool. Exit 0 and one line when the push may go; 1
// and the reason when it may not; 2 for a usage error.
//
//   node deploy/publish/guard.mjs --version V [--chart FILE]

import { readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";

const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?$/;

/** The files of a tar archive, by name (ustar: 512-byte headers, the size in octal). */
export function untar(bytes) {
  const files = new Map();
  let at = 0;
  while (at + 512 <= bytes.length) {
    const head = bytes.subarray(at, at + 512);
    if (head.every((b) => b === 0)) break;
    const text = (from, len) => new TextDecoder().decode(head.subarray(from, from + len)).replace(/\0.*$/s, "");
    const name = (text(345, 155) ? `${text(345, 155)}/` : "") + text(0, 100);
    const size = parseInt(text(124, 12).trim() || "0", 8);
    const type = text(156, 1);
    const body = bytes.subarray(at + 512, at + 512 + size);
    if (type === "0" || type === "") files.set(name, body);
    at += 512 + Math.ceil(size / 512) * 512;
  }
  return files;
}

/** A packaged chart's `version` and `appVersion`, from its Chart.yaml. */
export function chartVersions(tgz) {
  const files = untar(gunzipSync(tgz));
  const entry = [...files.keys()].find((n) => /^[^/]+\/Chart\.yaml$/.test(n));
  if (!entry) throw new Error("no Chart.yaml at the chart's top");
  const yaml = new TextDecoder().decode(files.get(entry));
  const field = (k) => {
    const m = yaml.match(new RegExp(`^${k}:\\s*["']?([^"'\\s]+)["']?\\s*$`, "m"));
    return m ? m[1] : null;
  };
  return { version: field("version"), appVersion: field("appVersion") };
}

/** Whether `version` may be pushed from the run `env` describes: null when it may, else the reason. */
export function refusal(version, env, chart) {
  const m = SEMVER.exec(version ?? "");
  if (!m) return `${JSON.stringify(version)} is not a SemVer version without build metadata`;
  const ref = env.GITHUB_REF ?? "";
  const workflow = env.GITHUB_WORKFLOW_REF ?? "";
  const repo = env.GITHUB_REPOSITORY ?? "";
  const tagRun = ref.startsWith("refs/tags/");
  if (m[4] === undefined) {
    const tag = `refs/tags/v${version}`;
    if (ref !== tag)
      return `${version} is a release: only its own tag's run publishes it (this run is ${ref || "no ref"})`;
    if (!repo || workflow !== `${repo}/.github/workflows/release.yml@${tag}`) {
      return `${version} is a release: only the release workflow publishes it (this run is ${workflow || "no workflow"})`;
    }
  } else {
    if (tagRun) return `${version} is a build of main: a tag's run never publishes one (${ref})`;
    if (ref !== "refs/heads/main")
      return `${version} is a build of main: only main's run publishes one (${ref || "no ref"})`;
  }
  if (chart) {
    const got = chartVersions(chart);
    if (got.version !== version || got.appVersion !== version) {
      return `the chart is version ${got.version} (app ${got.appVersion}), not ${version}`;
    }
  }
  return null;
}

/** The command line. */
export function main(argv, env) {
  const usage = [2, "usage: node deploy/publish/guard.mjs --version V [--chart FILE]"];
  const opts = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!["--version", "--chart"].includes(argv[i]) || argv[i + 1] === undefined) return usage;
    opts[argv[i]] = argv[i + 1];
  }
  const version = opts["--version"];
  const chartFile = opts["--chart"];
  if (!version) return usage;
  let chart = null;
  if (chartFile) {
    try {
      chart = readFileSync(chartFile);
    } catch (e) {
      return [1, `publish guard: cannot read the chart ${chartFile}: ${e.message}`];
    }
  }
  let why;
  try {
    why = refusal(version, env, chart);
  } catch (e) {
    why = `the chart does not read: ${e.message}`;
  }
  if (why) return [1, `publish guard: refused -- ${why}`];
  return [
    0,
    `publish guard: ${version} may be published from ${env.GITHUB_REF}${chartFile ? " (the chart's own version)" : ""}`,
  ];
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/publish/guard.mjs")) {
  const [code, line] = main(process.argv.slice(2), process.env);
  (code === 0 ? console.log : console.error)(line);
  process.exit(code);
}
