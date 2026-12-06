// SPDX-License-Identifier: MPL-2.0
//
// The publish guard's refusals (`node --test deploy/publish`; `cargo xtask deploy check` runs it): a release only from
// the release workflow's run of its own tag, a build of main only from main's run, a chart only at the version it is
// pushed as.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

import { chartVersions, main, refusal } from "./guard.mjs";

const REPO = "defteame/ngfxe";
const tagRun = (v, workflow = "release.yml") => ({
  GITHUB_REF: `refs/tags/v${v}`,
  GITHUB_WORKFLOW_REF: `${REPO}/.github/workflows/${workflow}@refs/tags/v${v}`,
  GITHUB_REPOSITORY: REPO,
});
const mainRun = (workflow = "dev.yml") => ({
  GITHUB_REF: "refs/heads/main",
  GITHUB_WORKFLOW_REF: `${REPO}/.github/workflows/${workflow}@refs/heads/main`,
  GITHUB_REPOSITORY: REPO,
});

/** A tar.gz holding `files` (name -> text), as helm packages a chart. */
function tgz(files) {
  const blocks = [];
  for (const [name, text] of Object.entries(files)) {
    const body = new TextEncoder().encode(text);
    const head = new Uint8Array(512);
    const put = (at, s) => head.set(new TextEncoder().encode(s), at);
    put(0, name);
    put(100, "0000644\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, `${body.length.toString(8).padStart(11, "0")}\0`);
    put(136, "00000000000\0");
    put(148, "        ");
    put(156, "0");
    put(257, "ustar\0");
    put(263, "00");
    const sum = head.reduce((a, b) => a + b, 0);
    put(148, `${sum.toString(8).padStart(6, "0")}\0 `);
    blocks.push(head, body, new Uint8Array((512 - (body.length % 512)) % 512));
  }
  blocks.push(new Uint8Array(1024));
  const all = new Uint8Array(blocks.reduce((n, b) => n + b.length, 0));
  let at = 0;
  for (const b of blocks) {
    all.set(b, at);
    at += b.length;
  }
  return gzipSync(all);
}

const chart = (version, app = version) =>
  tgz({
    "ngfxe-gateway/Chart.yaml": `apiVersion: v2\nname: ngfxe-gateway\nversion: ${version}\nappVersion: "${app}"\n`,
    "ngfxe-gateway/values.yaml": "image:\n  digest: sha256:00\n",
  });

test("a release is published only by the release workflow's run of its own tag", () => {
  assert.equal(refusal("0.2.0", tagRun("0.2.0")), null);
  assert.match(refusal("0.2.0", mainRun()), /only its own tag's run/);
  assert.match(refusal("0.2.0", tagRun("0.2.1")), /only its own tag's run/, "another tag's run");
  assert.match(refusal("0.2.0", tagRun("0.2.0", "dev.yml")), /only the release workflow/, "dev dispatched on the tag");
  assert.match(refusal("9.9.9", mainRun()), /release/, "a build job cannot publish what prod takes");
  const forked = { ...tagRun("0.2.0"), GITHUB_REPOSITORY: "someone/ngfxe" };
  assert.match(refusal("0.2.0", forked), /only the release workflow/, "another repository's workflow");
});

test("a build of main is published only by main's run, never by a tag's", () => {
  assert.equal(refusal("0.2.1-dev.40", mainRun()), null);
  assert.match(refusal("0.2.1-dev.40", tagRun("0.2.1")), /a tag's run never/);
  assert.match(refusal("0.2.1-dev.40", { ...mainRun(), GITHUB_REF: "refs/heads/topic" }), /only main's run/);
});

test("only a SemVer version without build metadata is ever pushed", () => {
  for (const bad of ["", "v0.1.0", "0.1", "0.1.0+b", "01.1.0", "0.1.0-", undefined]) {
    assert.ok(refusal(bad, mainRun()), String(bad));
  }
});

test("a chart is pushed only at the version it carries", () => {
  assert.deepEqual(chartVersions(chart("0.2.0")), { version: "0.2.0", appVersion: "0.2.0" });
  assert.equal(refusal("0.2.0", tagRun("0.2.0"), chart("0.2.0")), null);
  assert.match(refusal("0.2.1-dev.3", mainRun(), chart("9.9.9")), /the chart is version 9.9.9/);
  assert.match(refusal("0.2.0", tagRun("0.2.0"), chart("0.2.0", "0.1.0")), /app 0.1.0/);
});

test("the command line: exit 0 to go, 1 refused, 2 misused", () => {
  const dir = mkdtempSync(join(tmpdir(), "guard-"));
  try {
    const file = join(dir, "c.tgz");
    writeFileSync(file, chart("0.3.1-dev.9"));
    assert.equal(main(["--version", "0.3.1-dev.9", "--chart", file], mainRun())[0], 0);
    assert.equal(main(["--version", "0.3.1-dev.9", "--chart", file], tagRun("0.3.1"))[0], 1);
    assert.equal(main(["--version", "0.3.1-dev.9", "--chart", join(dir, "none.tgz")], mainRun())[0], 1);
    assert.equal(main(["--chart", file], mainRun())[0], 2);
    assert.equal(main(["--version", "0.3.1-dev.9", "--push"], mainRun())[0], 2);
    // as the workflow runs it: a process, its exit status
    const script = fileURLToPath(new URL("./guard.mjs", import.meta.url));
    const run = (env) =>
      spawnSync(process.execPath, [script, "--version", "0.3.1-dev.9", "--chart", file], {
        env: { ...process.env, ...env },
        encoding: "utf8",
      });
    const ok = run(mainRun());
    assert.equal(ok.status, 0, ok.stderr);
    assert.match(ok.stdout, /may be published/);
    const no = run(tagRun("0.3.1"));
    assert.equal(no.status, 1);
    assert.match(no.stderr, /refused/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
