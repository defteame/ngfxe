// SPDX-License-Identifier: MPL-2.0
//
// The commit the landing page alone is deployed from (`node --test deploy/release`; `cargo xtask deploy check` runs
// it), over made-up answers of GitHub's: green with dev's run among the green ones; refused, each in words, where dev
// has none, where a run still goes, failed or was cancelled, and for another commit's, branch's or event's runs.

import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { DEV, main } from "./main-green.mjs";

const SHA = "a1".repeat(20);

const run = (file, conclusion = "success", over = {}) => ({
  path: file.includes("/") ? file : `.github/workflows/${file}`,
  event: "push",
  head_branch: "main",
  head_sha: SHA,
  status: "completed",
  conclusion,
  html_url: "https://github.com/example/ngfxe/actions/runs/1",
  ...over,
});

/** The command over `runs`: its exit code and its words. */
function ask(runs, { text, argv } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "main-green-"));
  const file = join(dir, "runs.json");
  writeFileSync(file, text ?? JSON.stringify({ total_count: runs.length, workflow_runs: runs }));
  const said = [];
  const complained = [];
  const code = main(argv ?? [file, SHA], { say: (l) => said.push(l), complain: (l) => complained.push(l) });
  rmSync(dir, { recursive: true, force: true });
  return { code, said, why: complained.join("\n") };
}

test("dev's run green, and every other one green or skipped", () => {
  const all = ask([run(DEV), run("check.yml"), run("images.yml", "skipped")]);
  assert.deepEqual([all.code, all.why], [0, ""]);
  assert.equal(all.said.at(-1), `${SHA}: green on main, dev among them`);
  assert.equal(ask([run(`${DEV}@refs/heads/main`)]).code, 0, "a path with the ref it was read at");
});

test("no run of dev's, or one that did nothing, is no green commit", () => {
  for (const runs of [[], [run("check.yml")]]) {
    const r = ask(runs);
    assert.equal(r.code, 1);
    assert.match(r.why, /dev has no run of this commit/);
  }
  assert.match(ask([run(DEV, "skipped")]).why, /dev\.yml is not green \(skipped\)/);
});

test("a run that failed, was cancelled or still goes is named", () => {
  assert.match(ask([run(DEV, "failure")]).why, /dev\.yml is not green \(failure\): https:/);
  assert.match(ask([run(DEV), run("check.yml", "timed_out")]).why, /check\.yml is not green \(timed_out\)/);
  assert.match(ask([run(DEV, "cancelled")]).why, /a newer push took its place/);
  const going = ask([run(DEV, null, { status: "in_progress" }), run("check.yml")]);
  assert.equal(going.code, 1);
  assert.match(going.why, /dev\.yml still goes \(in_progress\)/);
});

test("another commit's runs, another branch's and another event's are not this commit's", () => {
  for (const over of [{ head_sha: "b2".repeat(20) }, { head_branch: "site-v1" }, { event: "workflow_dispatch" }]) {
    assert.match(ask([run(DEV, "success", over)]).why, /dev has no run of this commit/);
  }
});

test("arguments and files it cannot read", () => {
  assert.equal(ask([], { argv: [] }).code, 2);
  assert.equal(ask([], { argv: ["runs.json", "main"] }).code, 2);
  assert.equal(ask([], { text: "{}" }).code, 2);
  assert.equal(ask([], { text: "not json" }).code, 2);
});
