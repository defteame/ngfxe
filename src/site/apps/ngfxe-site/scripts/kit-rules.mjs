// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the landing site's sources (`npm run kit`, part of `npm run static`;
// `docs/architecture/ui.md#the-rules`). Today's findings are counted per file and rule in `kit-rules-baseline.json`,
// which only shrinks; `--write` writes today's counts.

import { join } from "node:path";

import { runKitRules } from "@ngfxe/ui-kit/lint/kit-rules";

const here = import.meta.dirname;
runKitRules({
  name: "the landing site",
  src: join(here, "..", "src"),
  baseline: join(here, "kit-rules-baseline.json"),
});
