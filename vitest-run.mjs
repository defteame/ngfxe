// SPDX-License-Identifier: MPL-2.0
// Runs a workspace's Vitest (`npm run test`: `node <this> run`) from its folder as the file system spells it. On Windows
// a shell may give the drive letter in lower case (`d:\…`): Node then loads Vitest from that path, Vitest spells its
// paths with an upper-case letter, and test files load a second copy, so every test fails ("Vitest failed to find the
// current suite"). Resolving the folder with `realpathSync.native` keeps one copy. Arguments and exit are Vitest's.
import { spawnSync } from "node:child_process";
import { realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";

const cwd = realpathSync.native(process.cwd());
const vitest = dirname(createRequire(join(cwd, "package.json")).resolve("vitest/package.json"));
const run = spawnSync(process.execPath, [join(vitest, "vitest.mjs"), ...process.argv.slice(2)], {
  cwd,
  stdio: "inherit",
});
if (run.error) throw run.error;
process.exit(run.status ?? 1);
