// SPDX-License-Identifier: MPL-2.0
// The running theme's stage rule (`../model/stage/rule.ts`): in a development build, the registry entry of the theme on
// the page (`data-ui-theme`; none: the default); in a release build, which has no registry, the default theme's. A
// theme asked for but not loaded (no `data-ui-theme` of it yet) uses the default's.

import { themeRegistry } from "@ngfxe/ui-kit/theme";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";

import { RELEASE_STAGE } from "../model/stage/rule";

/** Calls `f` each time the theme on `doc`'s page changes (`data-ui-theme`, a theme's stylesheet loaded); returns the
 *  observer's removal. */
export function onThemeChange(doc: Document, f: () => void): () => void {
  const o = new MutationObserver(() => {
    f();
  });
  o.observe(doc.documentElement, { attributes: true, attributeFilter: ["data-ui-theme"] });
  return () => {
    o.disconnect();
  };
}

/** The stage rule of the theme on `doc`'s page. */
export function runningStageRule(doc: Pick<Document, "documentElement"> = document): ThemeStage {
  const id = doc.documentElement.dataset.uiTheme ?? "default";
  return themeRegistry()?.themes.find((t) => t.id === id)?.stage ?? RELEASE_STAGE;
}
