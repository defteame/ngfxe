// SPDX-License-Identifier: MPL-2.0
// What a scene writes that holds a phone (an exported phone's zip, a flash image given as a file) goes with the run:
// `goneAtEnd(path)` has the file or the folder removed as this program ends, however it ends. A run that is stopped
// (SIGINT, SIGTERM, SIGHUP) ends as one that fails does; only a program killed outright leaves them, in the folder for
// temporary files (`NGFXE_TEST_TMP`, else the system's), where every scene writes them.
import { rmSync } from "node:fs";

const paths = new Set();

/** `path`, removed with all it holds as this program ends. */
export function goneAtEnd(path) {
  if (paths.size === 0) {
    process.on("exit", () => {
      for (const p of paths) rmSync(p, { recursive: true, force: true });
    });
    for (const [signal, n] of Object.entries({ SIGHUP: 1, SIGINT: 2, SIGTERM: 15 }))
      process.once(signal, () => process.exit(128 + n));
  }
  paths.add(path);
  return path;
}
