// SPDX-License-Identifier: MPL-2.0
// A sum of each built-in skin package as the build lays it beside the app's page (`skins/<package>/`), which the page
// asks the package's files with (`../src/core/skinFiles.ts`). `cargo xtask web` names the folder it lays there
// (`NGFXE_UI_SKINS`); a build or a server without it has no packages beside its page, and no sums.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** The variable that names the folder of the packages laid beside the page. */
export const SKINS_VARIABLE = "NGFXE_UI_SKINS";

/** The files under `dir` by their paths from it, in order. */
function filesOf(dir: string, under = ""): string[] {
  return readdirSync(join(dir, under), { withFileTypes: true })
    .flatMap((e) => (e.isDirectory() ? filesOf(dir, `${under}${e.name}/`) : [`${under}${e.name}`]))
    .sort();
}

/** Each package of `dir`: the first ten digits of the SHA-256 of its files' names and bytes, the small copies among
 *  them. */
export function skinSums(dir: string | undefined = process.env[SKINS_VARIABLE]): Record<string, string> {
  if (dir === undefined || dir === "") return {};
  const packages = readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory());
  if (packages.length === 0) throw new Error(`${SKINS_VARIABLE}=${dir}: no skin package in it`);
  return Object.fromEntries(
    packages
      .map((e) => e.name)
      .sort()
      .map((id) => {
        const h = createHash("sha256");
        for (const f of filesOf(join(dir, id))) {
          const bytes = readFileSync(join(dir, id, f));
          h.update(`${f} ${String(bytes.length)}\n`).update(bytes);
        }
        return [id, h.digest("hex").slice(0, 10)];
      }),
  );
}
