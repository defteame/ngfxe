// SPDX-License-Identifier: MPL-2.0
// Tests of the shot scripts' comparison (`./shot-diff.mjs`) and their build server (`./shoot.mjs`'s `serveDir`): a
// run's pictures the same, changed, new and missing against a baseline; the report and its pictures of the moves; a
// run accepted as the baseline; a picture's foot left out; a build's files served with their headers, a path out of it
// refused.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { pngEncode } from "./png.mjs";
import { serveDir, shotName, windowsOf } from "./shoot.mjs";
import { accept, compareRuns, writeReport } from "./shot-diff.mjs";

/** A 6 × 4 picture of one grey, a block of another where `at` says. */
function png(grey, at = null) {
  const px = Buffer.alloc(6 * 4 * 4);
  for (let i = 0; i < 24; i++) {
    const g = at !== null && i % 6 < 3 && i < 12 ? at : grey;
    px.set([g, g, g, 255], i * 4);
  }
  return pngEncode(6, 4, px);
}

test("a run against its baseline: the same, changed, new and missing, reported and accepted", () => {
  const root = mkdtempSync(join(tmpdir(), "shot-diff-"));
  try {
    const [baseline, run] = [join(root, "baseline"), join(root, "run")];
    mkdirSync(baseline);
    mkdirSync(run);
    writeFileSync(join(baseline, "a.png"), png(200));
    writeFileSync(join(run, "a.png"), png(200));
    writeFileSync(join(baseline, "b.png"), png(200));
    writeFileSync(join(run, "b.png"), png(200, 20));
    writeFileSync(join(run, "c.png"), png(10));
    writeFileSync(join(baseline, "d.png"), png(10));
    const results = compareRuns({ baseline, run, pixels: 2 });
    const by = Object.fromEntries(results.map((r) => [r.name, r.status]));
    assert.deepEqual(by, { a: "same", b: "differs", c: "new", d: "missing" });
    assert.equal(results.find((r) => r.name === "b").pixels, 6);
    writeReport({ baseline, run, results });
    const html = readFileSync(join(run, "report.html"), "utf8");
    assert.match(html, /4 shots: 1 the same, 1 differ, 1 new, 1 missing/);
    assert.ok(readFileSync(join(run, "diff", "b.png")).length > 0);
    accept({ baseline, run });
    assert.deepEqual(
      compareRuns({ baseline, run, pixels: 2 }).map((r) => r.status),
      ["same", "same", "same", "missing"],
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a picture's foot left out where asked: a change there alone is the same", () => {
  const root = mkdtempSync(join(tmpdir(), "shot-diff-foot-"));
  try {
    const [baseline, run] = [join(root, "baseline"), join(root, "run")];
    mkdirSync(baseline);
    mkdirSync(run);
    // 6 × 4, the last row another grey in the run
    const foot = (g) => {
      const px = Buffer.alloc(6 * 4 * 4);
      for (let i = 0; i < 24; i++) px.set(i >= 18 ? [g, g, g, 255] : [200, 200, 200, 255], i * 4);
      return pngEncode(6, 4, px);
    };
    writeFileSync(join(baseline, "a.png"), foot(200));
    writeFileSync(join(run, "a.png"), foot(20));
    assert.equal(compareRuns({ baseline, run, pixels: 2 })[0].status, "differs");
    assert.equal(compareRuns({ baseline, run, pixels: 2, maskBottom: 1 })[0].status, "same");
    assert.equal(compareRuns({ baseline, run, pixels: 0, maskBottom: 1 })[0].pixels, 0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a build's folder is served with its headers, and nothing outside it", async () => {
  const root = mkdtempSync(join(tmpdir(), "shoot-serve-"));
  try {
    mkdirSync(join(root, "site"));
    writeFileSync(join(root, "site", "index.html"), "<p>hello</p>");
    writeFileSync(join(root, "_headers"), "/*\n  X-Test: yes\n");
    const s = await serveDir(root);
    try {
      const ok = await fetch(new URL("site/", s.url));
      assert.equal(ok.status, 200);
      assert.equal(ok.headers.get("x-test"), "yes");
      assert.equal(await ok.text(), "<p>hello</p>");
      assert.equal((await fetch(new URL("nothing.html", s.url))).status, 404);
    } finally {
      await s.close();
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the windows asked, each named as the matrix names its shots", () => {
  const w = windowsOf(["390", "1440", "turned"], ["mouse", "finger"], ["dark"]);
  assert.deepEqual(
    w.map((c) => shotName("empty", c)),
    [
      "empty__390__mouse__dark",
      "empty__390__finger__dark",
      "empty__1440__mouse__dark",
      "empty__1440__finger__dark",
      "empty__turned__finger__dark",
    ],
  );
  assert.equal(w[1].dpr, 2);
  assert.equal(w[2].dpr, 1);
  assert.throws(() => windowsOf(["1000"], ["mouse"], ["dark"]), /no window 1000/);
});
