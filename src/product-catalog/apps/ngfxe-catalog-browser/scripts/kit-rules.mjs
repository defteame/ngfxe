// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the catalog browser's page (`npm run kit`, part of `npm run static`;
// `@ngfxe/ui-kit/lint/kit-rules`, `docs/architecture/ui.md#the-rules`): the type's findings none, the others held to
// `kit-rules-baseline.json`, a count a file for each rule, which only shrinks (`--write` writes today's counts). The
// shells' layout module alone may ask the window and the pointer.

import { join } from "node:path";

import { runKitRules } from "@ngfxe/ui-kit/lint/kit-rules";

const here = import.meta.dirname;
runKitRules({
  name: "the catalog browser's UI",
  src: join(here, "..", "src"),
  baseline: join(here, "kit-rules-baseline.json"),
  allowPlatform: ["shared/layout/"],
});
