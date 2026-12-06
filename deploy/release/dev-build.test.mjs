// SPDX-License-Identifier: MPL-2.0
//
// The release's app guard (`node --test deploy/release`; `cargo xtask deploy check` runs it) over hand-written folders
// in the shape of GitHub's API (`fixtures/<case>/`: dev's runs, each run's commit and verdict, the runs' jobs and
// artifacts; no gh, no token, no network; every id, time and commit made up). f8a9b0c1d's run failed its app-build, so
// its deploy never ran, and stops; e7f8a9b0c's was built, deployed and kept, and passes. Beside them, each stop and
// way through: a gateway-only tag after an app change passes through the run that built the app; the tagged commit's
// own failed build stops though an older run of it succeeded; a failed deploy stops; an expired build stops with the
// re-run's advice; main's head rebuilt by an `app: rebuild` dispatch passes through that run; a walk with no run of
// this app stops with the re-run's advice; a run still building stops; a release that ships no app wants none.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { FIX_MAIN, LIMIT, REBUILD, choose, gathered, main } from "./dev-build.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const at = (name) => join(HERE, "fixtures", name);
const url = (id) => `https://github.com/example/ngfxe/actions/runs/${id}`;
/** The tagged commit of a case: its newest `same` commit. */
const shaOf = (name) =>
  readFileSync(join(at(name), "commits.txt"), "utf8")
    .split("\n")
    .map((l) => l.split(" "))
    .find(([, v]) => v === "same")?.[0] ?? "0".repeat(40);
/** The guard over a case's folder, the release shipping the app. */
const walk = (name, sha = shaOf(name)) => choose({ ...gathered(at(name)), sha, needed: true });

test("f8a9b0c1d (a run whose app-build failed, its jobs in a run's shape): the release stops", () => {
  const got = walk("f8a9b0c1d");
  assert.equal(got.run, null);
  assert.equal(got.stop, `dev did not build this app: ${url(50000001414)} (app-build: failure) -- ${FIX_MAIN}`);
  assert.match(
    got.log.join("\n"),
    /run 50000001414 \(push, f8a9b0c1d, .*\): the app unchanged from it; app-build failure: stops/,
  );
});

test("e7f8a9b0c (a run in its shape): built, deployed and kept, so the release passes", () => {
  const got = walk("e7f8a9b0c");
  assert.equal(got.stop, null);
  assert.equal(got.run, 50000001313);
  assert.match(got.log.join("\n"), /run 50000001313 .*app-build success, app deploy success, its artifact kept: taken/);
});

test("a gateway-only tag after an app change passes through the run that built that app", () => {
  const got = walk("gateway-only");
  assert.equal(got.stop, null);
  assert.equal(got.run, 50000000101);
  const log = got.log.join("\n");
  assert.match(
    log,
    /run 50000000202 .*app-build skipped \(the app unchanged since dev's last app deploy\); passed over/,
  );
  assert.match(log, /run 50000000101 .*: taken/);
});

test("the tagged commit's own failed app-build stops, though an older run of it succeeded", () => {
  const got = walk("own-build-failed");
  assert.equal(got.run, null);
  assert.equal(got.stop, `dev did not build this app: ${url(50000000404)} (app-build: failure) -- ${FIX_MAIN}`);
});

test("a build whose deploy failed stops: what dev ran is what it deployed", () => {
  const got = walk("deploy-failed");
  assert.equal(got.run, null);
  assert.equal(got.stop, `dev did not deploy this app: ${url(50000000505)} (app deploy: failure) -- ${FIX_MAIN}`);
});

test("a build whose deploy was skipped, or is missing, stops alike", () => {
  const g = gathered(at("deploy-failed"));
  const jobs = new Map([
    [50000000505, g.jobs.get(50000000505).map((j) => (j.name === "app deploy" ? { ...j, conclusion: "skipped" } : j))],
  ]);
  assert.match(
    choose({ ...g, jobs, sha: shaOf("deploy-failed"), needed: true }).stop,
    /\(app deploy: skipped\) -- fix main/,
  );
  const none = new Map([[50000000505, g.jobs.get(50000000505).filter((j) => j.name !== "app deploy")]]);
  assert.match(choose({ ...g, jobs: none, sha: shaOf("deploy-failed"), needed: true }).stop, /\(app deploy: none\)/);
});

test("an expired build stops with the re-run's way through, never a rebuild of the tag", () => {
  const got = walk("expired");
  assert.equal(got.run, null);
  assert.equal(got.stop, `dev's build of this app has expired: ${url(50000000606)} -- ${REBUILD}`);
  assert.match(got.log.join("\n"), /run 50000000707 .*: not a commit this one descends from; passed over/);
});

test("main's head rebuilt by a dispatch with app: rebuild passes through that run", () => {
  const got = walk("rebuild-dispatch");
  assert.equal(got.stop, null);
  assert.equal(got.run, 50000000909);
  assert.match(got.log.join("\n"), /run 50000000909 \(workflow_dispatch, a6b7c8d9e, .*: taken/);
});

test("a walk with no run of this app stops with the re-run's way through, and its bound said", () => {
  const sha = "b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6";
  const got = walk("none-found", sha);
  assert.equal(got.run, null);
  assert.equal(
    got.stop,
    `dev did not build this app: none of dev's newest 2 runs on main built b7c8d9e0f's app -- ${REBUILD}`,
  );
  assert.match(got.log[0], new RegExp(`dev's newest 2 runs on main \\(at most ${LIMIT}\\)`));
  assert.match(got.log.join("\n"), /run 50000001010 .*: the app changed since it; passed over/);
});

test("the walk looks no further than its bound", () => {
  const g = gathered(at("gateway-only"));
  const got = choose({ ...g, sha: shaOf("gateway-only"), needed: true, limit: 1 });
  assert.match(got.stop, /none of dev's newest 1 runs on main/);
});

test("a run still building stops until it ends", () => {
  const g = gathered(at("e7f8a9b0c"));
  const id = 50000001313;
  const jobs = new Map([
    [id, g.jobs.get(id).map((j) => (j.name === "app-build" ? { ...j, status: "in_progress", conclusion: null } : j))],
  ]);
  const got = choose({ ...g, jobs, sha: shaOf("e7f8a9b0c"), needed: true });
  assert.equal(
    got.stop,
    `dev is still building this app: ${url(id)} (app-build: in_progress) -- let it end, then run the release again`,
  );
});

test("a release that ships neither the app nor the desktop programs wants no build of dev's", () => {
  const got = choose({ ...gathered(at("f8a9b0c1d")), sha: shaOf("f8a9b0c1d"), needed: false });
  assert.deepEqual([got.run, got.stop], [null, null]);
});

test("the command line: the commits and the runs of this app it lists, its output, its stop and its exit", () => {
  const dir = at("rebuild-dispatch");
  assert.deepEqual(main(["shas", "--dir", dir])[1], [
    "a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3a4b5",
    "e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2f3",
  ]);
  assert.deepEqual(main(["candidates", "--dir", dir])[1], ["50000000909", "50000000808", "50000000606"]);
  const tmp = mkdtempSync(join(tmpdir(), "ngfxe-dev-build-"));
  try {
    const out = join(tmp, "output");
    const script = join(HERE, "dev-build.mjs");
    const ok = spawnSync(
      process.execPath,
      [script, "choose", "--dir", dir, "--sha", shaOf("rebuild-dispatch"), "--needed", "true", "--output", out],
      { encoding: "utf8" },
    );
    assert.equal(ok.status, 0, ok.stderr);
    assert.equal(readFileSync(out, "utf8"), "run=50000000909\n");
    assert.match(ok.stdout, /dev's run 50000000909: its app-build is the release's/);
    const stop = spawnSync(
      process.execPath,
      [script, "choose", "--dir", at("f8a9b0c1d"), "--sha", shaOf("f8a9b0c1d"), "--needed", "true", "--output", out],
      { encoding: "utf8" },
    );
    assert.equal(stop.status, 1);
    assert.match(stop.stderr, /^::error::dev did not build this app: .*50000001414 \(app-build: failure\)/m);
    assert.equal(readFileSync(out, "utf8"), "run=50000000909\n");
    assert.equal(main(["choose", "--dir", dir])[0], 2);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
