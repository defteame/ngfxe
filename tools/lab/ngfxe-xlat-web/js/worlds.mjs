// SPDX-License-Identifier: MPL-2.0
// The Node drivers' worlds (run.mjs, browser.mjs; never the browser's worker, which has no file system): a recorded
// world named on the command line, or a folder of them.

import fs from "node:fs";
import path from "node:path";

/// The worlds `arg` names: a folder's `.xlw` files in name order, else `arg` itself.
export function worldsOf(arg) {
  if (!fs.statSync(arg, { throwIfNoEntry: false })?.isDirectory()) return [arg];
  return fs
    .readdirSync(arg)
    .filter((f) => f.endsWith(".xlw"))
    .sort()
    .map((f) => path.join(arg, f));
}
