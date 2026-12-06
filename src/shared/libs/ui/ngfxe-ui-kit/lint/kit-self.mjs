// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the kit's own sources (`npm run kit`, part of `npm run static`): the type's roles,
// tokens where a token belongs (`dark:` among them), no layout property animated. Its stylesheets may select its own
// elements, and its presentation components branch on the device. Today's findings are counted per file and rule in
// `kit-baseline.json`, which only shrinks; `--write` writes today's counts.

import { join } from "node:path";

import { KIT_SOURCES, runKitRules } from "./kit-rules.mjs";

runKitRules({
  name: "the kit",
  src: KIT_SOURCES,
  baseline: join(import.meta.dirname, "kit-baseline.json"),
  allowPlatform: [""],
  kit: true,
});
