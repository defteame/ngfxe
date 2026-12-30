// SPDX-License-Identifier: MPL-2.0
//
// The programs built ahead of a release's tag (`node --test deploy/release`; `cargo xtask deploy check` runs it), over
// a made-up GitHub (no gh, no token, no network; every id, time and commit made up): the right run's files are taken; a
// run of another commit, version or app build, a changed, missing or added file, a red run and a run that is not
// desktop.yml's on main are passed over, each in words; a run that still goes is waited for. And the workflow that
// builds them says the line this reads, before it hands the files over.

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { ARTIFACT, JOB, LINE, WORKFLOW, github, main, treeSha256 } from "./desktop-ahead.mjs";

const REPO = "example/ngfxe";
const SHA = "a1".repeat(20);
const APP = "b2".repeat(32);
const FILES = {
  "ngfxe-windows-x64-portable.zip": "the app",
  "ngfxe-fw-studio-windows-x64-portable.zip": "the studio",
};
/** The two files' SHA-256 as `.github/scripts/tree-sha256.sh` gave it over a folder of them. */
const SUM = "2ba0848935bf1e95c4ada1f1c1cd359554ad2fc9b3977c307ddd563136d9db9a";

const line = ({ commit = SHA, version = "1.2.3", app = APP, files = SUM } = {}) =>
  `desktop: built ahead, commit ${commit}, version ${version}, app ${app}, files ${files}`;
const log = (...lines) =>
  [
    "\uFEFF2026-01-02T03:04:05.0000000Z Current runner version",
    // the step's own command, as a runner prints it before it runs it: no line of the job's
    '2026-01-02T03:04:05.1000000Z \u001b[36;1mecho "desktop: built ahead, commit $GITHUB_SHA, version $VERSION"\u001b[0m',
    ...lines.map((l) => `2026-01-02T03:04:06.0000000Z ${l}`),
    "2026-01-02T03:04:07.0000000Z Uploading artifact",
  ].join("\r\n");

/** A run of desktop.yml's on main, of the tag's commit, green; `over` lays another shape over it. */
const run = (id, over = {}) => ({
  id,
  path: WORKFLOW,
  event: "workflow_dispatch",
  head_branch: "main",
  head_sha: SHA,
  status: "completed",
  conclusion: "success",
  created_at: `2026-01-02T03:00:${String(id % 60).padStart(2, "0")}Z`,
  html_url: `https://github.com/${REPO}/actions/runs/${id}`,
  repository: { full_name: REPO },
  head_repository: { full_name: REPO },
  ...over,
});

/**
 * The command over a GitHub of `looks` (a list of runs a look; the last one stays), each run's log, jobs, artifacts and
 * files as given or the right ones: `{ code, words, out, files, slept }`.
 */
async function look(looks, { logs = {}, jobs = {}, artifacts = {}, files = {}, wait = "75", fail = () => false } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "desktop-ahead-"));
  const words = [];
  let slept = 0;
  let asked = 0;
  const gh = (args) => {
    if (fail(args, asked)) {
      asked += 1;
      throw Object.assign(new Error("Command failed"), { stderr: "gh: HTTP 502\nmore" });
    }
    if (args[0] === "run") {
      assert.deepEqual(args.slice(0, 2), ["run", "download"]);
      for (const [n, text] of Object.entries(files[args[2]] ?? FILES)) writeFileSync(join(args.at(-1), n), text);
      return "";
    }
    const path = args.at(-1);
    const id = /\/(?:runs|jobs)\/(\d+)\//.exec(path)?.[1];
    if (path.endsWith("/logs")) return logs[id] ?? log(line());
    if (path.includes("/jobs?")) {
      return JSON.stringify({
        jobs: jobs[id] ?? [
          { id: 7, name: "plan", conclusion: "success" },
          { id: Number(id), name: JOB, conclusion: "success" },
        ],
      });
    }
    if (path.includes("/artifacts?")) {
      return JSON.stringify({
        artifacts: artifacts[id] ?? [{ name: ARTIFACT, expired: false }, { name: "app-build" }],
      });
    }
    assert.match(path, /\/workflows\/desktop\.yml\/runs\?branch=main&event=workflow_dispatch&/);
    return JSON.stringify({ workflow_runs: looks[Math.min(asked++, looks.length - 1)] });
  };
  try {
    const at = join(dir, "files");
    const output = join(dir, "output");
    const argv = ["--repo", REPO, "--sha", SHA, "--version", "1.2.3", "--app", APP, "--files"];
    argv.push(Object.keys(FILES).join(" "), "--dir", at, "--wait", wait, "--output", output);
    const code = await main(argv, {
      hub: github(REPO, gh),
      say: (l) => words.push(l),
      sleep: async (s) => void (slept += s),
    });
    const out = readFileSync(output, "utf8");
    return { code, words: words.join("\n"), out, files: out.includes(`sha256=${SUM}`) ? readdirSync(at) : [], slept };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Nothing was taken, the command ended green, and it said `why`. */
function passedOver(got, why) {
  assert.equal(got.code, 0);
  assert.equal(got.out, "run=\nsha256=\n");
  assert.match(got.words, why);
  assert.match(got.words, /none to take: the release builds the desktop programs itself$/);
}

test("this commit's green run: its files are taken", async () => {
  const got = await look([[run(11)]]);
  assert.equal(got.code, 0);
  assert.equal(got.out, `run=11\nsha256=${SUM}\n`);
  assert.deepEqual(got.files.sort(), Object.keys(FILES).sort());
  assert.equal(got.slept, 0);
  // the path as the API gives it with the ref it was read at
  assert.match((await look([[run(11, { path: `${WORKFLOW}@refs/heads/main` })]])).out, /^run=11\n/);
});

test("another commit's run is passed over", async () => {
  passedOver(await look([[run(11, { head_sha: "c3".repeat(20) })]]), /it is of another commit, c3c3c3c3c; passed over/);
  // its job's own word counts too
  const logs = { 11: log(line({ commit: "c3".repeat(20) })) };
  passedOver(await look([[run(11)]], { logs }), /its files are of c3c3c3c3c; passed over/);
});

test("another version's programs are passed over, and those over another app build", async () => {
  const older = { 11: log(line({ version: "1.2.2" })) };
  passedOver(
    await look([[run(11)]], { logs: older }),
    /its programs are 1\.2\.2, this release is 1\.2\.3; passed over/,
  );
  const app = { 11: log(line({ app: "d4".repeat(32) })) };
  passedOver(await look([[run(11)]], { logs: app }), /it carries another app build, SHA-256 d4d4.*, not b2b2/);
});

test("a changed, a missing or an added file is passed over", async () => {
  const [zip, studio] = Object.keys(FILES);
  const changed = { 11: { ...FILES, [zip]: "the app, changed" } };
  passedOver(
    await look([[run(11)]], { files: changed }),
    /its files are not those its job made: SHA-256 [0-9a-f]{64}, /,
  );
  passedOver(
    await look([[run(11)]], { files: { 11: { [zip]: FILES[zip] } } }),
    /it holds ngfxe-windows\S+, not ngfxe-fw/,
  );
  const added = { 11: { ...FILES, "more.zip": "" } };
  passedOver(await look([[run(11)]], { files: added }), /it holds more\.zip, ngfxe-fw-studio\S+, \S+, not /);
  assert.ok(studio);
});

test("a red run is passed over, and one whose job is not the one green `desktop`", async () => {
  passedOver(await look([[run(11, { conclusion: "failure" })]]), /it ended failure; passed over/);
  passedOver(await look([[run(11, { conclusion: "cancelled" })]]), /it ended cancelled; passed over/);
  passedOver(await look([[run(11)]], { jobs: { 11: [] } }), /it has 0 jobs named desktop, not one/);
  const skipped = { 11: [{ id: 11, name: JOB, conclusion: "skipped" }] };
  passedOver(await look([[run(11)]], { jobs: skipped }), /its job desktop ended skipped/);
});

test("a run that still goes is waited for: taken when it ends green, passed over when red", async () => {
  const going = [run(11, { status: "in_progress", conclusion: null })];
  const taken = await look([going, going, [run(11)]]);
  assert.equal(taken.out, `run=11\nsha256=${SUM}\n`);
  assert.equal(taken.slept, 60);
  assert.match(taken.words, /still goes \(in_progress\): waited for/);
  const red = await look([going, [run(11, { conclusion: "failure" })]]);
  passedOver(red, /it ended failure; passed over/);
  // ended, its end not yet told
  const untold = await look([[run(11, { conclusion: null })], [run(11)]]);
  assert.equal(untold.out, `run=11\nsha256=${SUM}\n`);
  // no longer than it is told to
  passedOver(await look([going], { wait: "0" }), /still goes \(in_progress\); waited 0 minutes/);
});

test("the newest green run is taken beside a red one and one that still goes", async () => {
  const runs = [run(11), run(12, { conclusion: "failure" }), run(13, { status: "queued", conclusion: null })];
  assert.match((await look([runs])).out, /^run=11\n/);
  assert.match((await look([[run(11), run(12)]])).out, /^run=12\n/);
});

test("a run that is not desktop.yml's, started by hand on this repository's main, is passed over", async () => {
  const of = (over) => look([[run(11, over)]]);
  passedOver(await of({ path: ".github/workflows/other.yml" }), /it is a run of \.github\/workflows\/other\.yml/);
  passedOver(await of({ event: "push" }), /it was started by push/);
  passedOver(await of({ head_branch: "other" }), /it is of other, not of main/);
  passedOver(await of({ head_repository: { full_name: "else/ngfxe" } }), /it is another repository's/);
  passedOver(await look([[]]), /none to take/);
});

test("files named twice in a log, or none, and an artifact that is gone, are passed over", async () => {
  passedOver(
    await look([[run(11)]], { logs: { 11: log(line(), line()) } }),
    /its log names its files 2 times, not once/,
  );
  passedOver(await look([[run(11)]], { logs: { 11: log() } }), /GitHub did not give its files; passed over/);
  const expired = { 11: [{ name: ARTIFACT, expired: true }] };
  passedOver(await look([[run(11)]], { artifacts: expired }), /its artifact has expired/);
  passedOver(await look([[run(11)]], { artifacts: { 11: [] } }), /it lists no artifact of its programs/);
});

test("a call of gh's that fails is made again, then given up, and the command still ends green", async () => {
  const once = await look([[run(11)], [run(11)]], { fail: (_, n) => n === 0 });
  assert.match(once.out, /^run=11\n/);
  assert.match(once.words, /the runs of desktop\.yml: gh: HTTP 502\n/);
  passedOver(await look([[run(11)]], { fail: () => true }), /HTTP 502/);
});

test("a usage error says so and takes nothing", async () => {
  const words = [];
  assert.equal(await main(["--sha", "short"], { say: (l) => words.push(l) }), 2);
  assert.match(words[0], /^usage: node deploy\/release\/desktop-ahead\.mjs --repo/);
});

test("a folder's SHA-256 is tree-sha256.sh's", () => {
  const dir = mkdtempSync(join(tmpdir(), "tree-"));
  try {
    for (const [n, text] of Object.entries(FILES)) writeFileSync(join(dir, n), text);
    writeFileSync(join(dir, ".hidden"), "no artifact keeps it");
    assert.equal(treeSha256(dir), SUM);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("desktop.yml says the line this reads, once, before it hands the files over", () => {
  const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
  const text = readFileSync(join(root, WORKFLOW), "utf8");
  const echo = [...text.matchAll(/^ +echo "(desktop: built ahead, .*)"$/gm)];
  assert.equal(echo.length, 1);
  const values = { GITHUB_SHA: SHA, VERSION: "1.2.3", APP_SHA256: APP, FILES_SHA256: SUM };
  const printed = echo[0][1].replace(/\$([A-Z0-9_]+)/g, (_, n) => values[n]);
  assert.deepEqual(LINE.exec(printed)?.slice(1), [SHA, "1.2.3", APP, SUM]);
  assert.ok(echo[0].index < text.indexOf(`name: ${ARTIFACT}\n          path:`), "said before the upload");
});
