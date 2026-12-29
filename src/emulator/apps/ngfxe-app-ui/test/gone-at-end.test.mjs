// SPDX-License-Identifier: MPL-2.0
// `goneAtEnd`'s files are gone however the program that wrote them ended.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const HERE = new URL("./gone-at-end.mjs", import.meta.url).href;

/** A program that writes an export into a folder of its own, says so, then does `then`: how it ended, and what is left. */
async function left(then, signal) {
  const dir = mkdtempSync(join(tmpdir(), "gone-at-end-"));
  try {
    const at = join(dir, "downloads");
    const program = spawn(process.execPath, [
      "--input-type=module",
      "-e",
      `import { mkdirSync, writeFileSync } from "node:fs";
       import { goneAtEnd } from ${JSON.stringify(HERE)};
       mkdirSync(goneAtEnd(${JSON.stringify(at)}));
       writeFileSync(${JSON.stringify(join(at, "phone.zip"))}, "PK");
       console.log("written");
       ${then}`,
    ]);
    const ended = once(program, "exit");
    await once(program.stdout, "data");
    const was = existsSync(join(at, "phone.zip"));
    if (signal) program.kill(signal);
    const [code] = await ended;
    return { was, code, there: existsSync(at) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const WAITS = `await new Promise((r) => process.stdin.once("data", r));`;

test("a run that ends, and one that fails, leave no export", async () => {
  assert.equal((await left("await 0;")).there, false);
  const failed = await left(`throw new Error("a step");`);
  assert.deepEqual([failed.code, failed.there], [1, false]);
});

// Windows ends a program at once for these signals: nothing in it runs any more
test("a run that is stopped leaves no export", { skip: process.platform === "win32" }, async () => {
  for (const [signal, code] of [
    ["SIGTERM", 143],
    ["SIGINT", 130],
    ["SIGHUP", 129],
  ])
    assert.deepEqual(await left(WAITS, signal), { was: true, code, there: false }, signal);
});
