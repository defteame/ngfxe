// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the brand's parts, as over the apps that show them (`npm run kit`, part of
// `npm run static`; `@ngfxe/ui-kit/lint/kit-rules`, `docs/architecture/ui.md#the-rules`). `kit-rules-baseline.json`
// holds each rule's count per file, and the counts only shrink; `--write` records the current counts.

import { join } from "node:path";

import { runKitRules } from "@ngfxe/ui-kit/lint/kit-rules";

const here = import.meta.dirname;
runKitRules({
  name: "the brand's parts",
  src: join(here, "..", "src"),
  baseline: join(here, "kit-rules-baseline.json"),
});
