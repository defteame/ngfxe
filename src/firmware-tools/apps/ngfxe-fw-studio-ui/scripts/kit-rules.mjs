// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the firmware studio's sources (`npm run kit`, part of `npm run static`;
// `@ngfxe/ui-kit/lint/kit-rules`, `docs/architecture/ui.md#the-rules`). `kit-rules-baseline.json` holds each rule's
// count per file, and the counts only shrink; `--write` records the current counts.

import { join } from "node:path";

import { runKitRules } from "@ngfxe/ui-kit/lint/kit-rules";

const here = import.meta.dirname;
runKitRules({
  name: "the firmware studio's UI",
  src: join(here, "..", "src"),
  baseline: join(here, "kit-rules-baseline.json"),
});
