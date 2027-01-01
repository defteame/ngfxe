// SPDX-License-Identifier: MPL-2.0
// A release is published whole: each file it lacks here or on GitHub is said, and stops it (deploy/release/complete.mjs).

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { main, missing, unlike } from "./complete.mjs";

const APK = "ngfxe-android.apk";
const ZIP = "ngfxe-windows-x64-portable.zip";
const sha = (text) => createHash("sha256").update(text).digest("hex");
const file = (text) => ({ size: text.length, sha256: sha(text) });
const asset = (name, text) => ({ name, state: "uploaded", size: text.length, digest: `sha256:${sha(text)}` });
const HAVE = new Map([
  [APK, file("the app")],
  [ZIP, file("the zip")],
]);

test("a file that is not there, empty or of no release's is said", () => {
  assert.deepEqual(missing([APK, ZIP], HAVE), []);
  assert.deepEqual(missing([APK, ZIP], new Map([[ZIP, file("the zip")]])), [`${APK} is not there`]);
  assert.deepEqual(missing([APK], new Map([[APK, file("")]])), [`${APK} is empty`]);
  assert.deepEqual(missing([APK], HAVE), [`${ZIP} is no file of a release`]);
  assert.equal(missing([], new Map()).length, 1);
});

test("GitHub's files are the folder's, whole", () => {
  const good = [asset(ZIP, "the zip"), asset(APK, "the app")];
  assert.deepEqual(unlike(HAVE, good), []);
  assert.deepEqual(unlike(HAVE, [good[0]]), [`GitHub has no ${APK}`]);
  for (const [other, says] of [
    [{ state: "starter" }, /only in part \(starter\)/],
    [{ size: 3 }, /has 3 bytes, not 7/],
    [{ digest: `sha256:${sha("other")}` }, /not sha256:/],
    [{ digest: null }, /of no known SHA-256/],
  ]) {
    const why = unlike(HAVE, [good[0], { ...good[1], ...other }]);
    assert.equal(why.length, 1);
    assert.match(why[0], says);
  }
  // one added by hand
  assert.deepEqual(unlike(HAVE, [...good, asset("more.zip", "x")]), []);
});

test("the command line reads the folder and gh's list, and fails where something is missing", () => {
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-complete-"));
  const lists = mkdtempSync(join(tmpdir(), "ngfxe-complete-"));
  try {
    writeFileSync(join(dir, APK), "the app");
    writeFileSync(join(dir, ZIP), "the zip");
    const names = `${ZIP} ${APK} `;
    assert.equal(main(["--dir", dir, "--files", names])[0], 0);
    assert.equal(main(["--dir", dir, "--files", `${names} ngfxe-update.json`])[0], 1);
    const assets = join(lists, "assets.json");
    writeFileSync(assets, JSON.stringify({ assets: [asset(ZIP, "the zip"), asset(APK, "the app")] }));
    assert.equal(main(["--dir", dir, "--files", names, "--assets", assets])[0], 0);
    writeFileSync(assets, JSON.stringify({ assets: [asset(ZIP, "the zip")] }));
    const [code, , err] = main(["--dir", dir, "--files", names, "--assets", assets]);
    assert.equal(code, 1);
    assert.match(err[0], /^::error::the release is not whole: GitHub has no ngfxe-android\.apk/);
    for (const bad of [[], ["--dir", dir], ["--files", names], ["--dir", dir, "--files"], ["--what", "x"]]) {
      assert.equal(main(bad)[0], 2);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
    rmSync(lists, { recursive: true, force: true });
  }
});
