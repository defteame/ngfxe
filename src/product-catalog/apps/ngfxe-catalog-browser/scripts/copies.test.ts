// SPDX-License-Identifier: MPL-2.0
// The page's files that are the app's (repo-policy.toml [copies]).
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, it } from "vitest";

const HERE = join(import.meta.dirname, "..");
const APP = join(HERE, "../../../emulator/apps/ngfxe-app-ui");

it("the boot script is the app's", () => {
  const ours = readFileSync(join(HERE, "public/appearance.js"));
  const app = readFileSync(join(APP, "public/appearance.js"));
  expect(ours.equals(app)).toBe(true);
});
