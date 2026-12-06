// SPDX-License-Identifier: MPL-2.0
// The running theme's stage rule: a release's (no registry) is the default theme's; a development build's the registry
// entry of the theme on the page, else the default's while that theme is not loaded.

import { REGISTRY_HOOK } from "@ngfxe/ui-kit/theme";
import { afterEach, describe, expect, it } from "vitest";

import { RELEASE_STAGE } from "../model/stage/rule";
import { onThemeChange, runningStageRule } from "./stageRule";

const page = (theme?: string) =>
  ({ documentElement: { dataset: theme === undefined ? {} : { uiTheme: theme } } }) as unknown as Document;

afterEach(() => {
  Reflect.deleteProperty(globalThis, REGISTRY_HOOK);
  document.documentElement.removeAttribute("data-ui-theme");
  document.documentElement.removeAttribute("data-mode");
});

describe("the running theme's stage rule", () => {
  it("is the default theme's in a release's build", () => {
    expect(RELEASE_STAGE).toEqual({ default: "minimal", lights: ["RH-37"] });
    expect(runningStageRule(page())).toEqual(RELEASE_STAGE);
    expect(runningStageRule(page("default"))).toEqual(RELEASE_STAGE);
  });

  it("tells of each change of the theme on the page, until stopped", async () => {
    let told = 0;
    const stop = onThemeChange(document, () => {
      told++;
    });
    document.documentElement.setAttribute("data-ui-theme", "spare");
    await Promise.resolve();
    expect(told).toBe(1);
    // another attribute: nothing
    document.documentElement.setAttribute("data-mode", "dark");
    await Promise.resolve();
    expect(told).toBe(1);
    stop();
    document.documentElement.removeAttribute("data-ui-theme");
    await Promise.resolve();
    expect(told).toBe(1);
  });

  it("is the registry entry of the theme on the page in a development build, the default's where none is on it", () => {
    const odd = { default: "dynamic", lights: [] };
    (globalThis as Record<string, unknown>)[REGISTRY_HOOK] = {
      themes: [
        { id: "default", name: "Monolith", stage: RELEASE_STAGE },
        { id: "odd", name: "Odd", stage: odd },
      ],
      load: () => Promise.resolve(),
    };
    expect(runningStageRule(page("odd"))).toEqual(odd);
    // the theme asked for not on the page yet (its stylesheet loading, or failed): the default's
    expect(runningStageRule(page())).toEqual(RELEASE_STAGE);
    // a theme the registry has not
    expect(runningStageRule(page("gone"))).toEqual(RELEASE_STAGE);
  });
});
