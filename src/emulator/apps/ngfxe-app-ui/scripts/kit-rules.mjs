// SPDX-License-Identifier: MPL-2.0
// The design system's rules over the app's sources (`npm run kit`, part of `npm run static`;
// `@ngfxe/ui-kit/lint/kit-rules`, `docs/architecture/ui.md#the-rules`). Current findings are counted per file and rule
// in `kit-rules-baseline.json`, and the counts only go down: `--write` records them after a change removes some. The
// type rule has no baseline.

import { join } from "node:path";

import { runKitRules } from "@ngfxe/ui-kit/lint/kit-rules";

const here = import.meta.dirname;
runKitRules({
  name: "the emulator's UI",
  src: join(here, "..", "src"),
  baseline: join(here, "kit-rules-baseline.json"),
  // platform branches: the app's layout (the page height of an iOS home-screen app, the shells' choice) and the
  // tests' page (`test/`: a window of a test's width)
  allowPlatform: ["shared/layout/", "test/"],
  // where the layout is chosen: the running phone's shells
  shells: ["features/phone/shell/"],
  // modules that may ask what the device can do
  env: [
    // the installed app's display mode and the system's colours
    { file: "store/install.ts" },
    // whether a finger is there to feel the vibra (one pointer query)
    { file: "core/haptics.ts", any: true },
    // the system colours the stage's halo is drawn in
    { file: "features/phone/stage/haloCanvas.ts" },
  ],
});
