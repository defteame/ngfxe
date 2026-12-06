// SPDX-License-Identifier: MPL-2.0
// The app's half of the theme's contract (the kit's `@ngfxe/ui-kit/theme`): the app's store keeps a choice under the kit's
// two keys, which every page of the origin reads at its start (the firmware studio's store's own test reads them too).

import { describe, expect, it } from "vitest";

import { HUE_KEY, MODE_KEY, readAppearance } from "@ngfxe/ui-kit/theme";

import { started } from "../../test/harness";

describe("the app's mode and hue", () => {
  it("are kept under the kit's keys, as any page of the origin reads them", async () => {
    const h = await started();
    h.store.getState().setMode("light");
    h.store.getState().setHue("rose");
    expect(h.deps.stored.get(MODE_KEY)).toBe("light");
    expect(h.deps.stored.get(HUE_KEY)).toBe("rose");
    expect(readAppearance((k) => h.deps.stored.get(k) ?? null)).toMatchObject({ mode: "light", hue: "rose" });
  });
});
