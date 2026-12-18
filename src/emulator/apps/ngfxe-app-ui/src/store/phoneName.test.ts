// SPDX-License-Identifier: MPL-2.0
// The running phone's name as the bars say it (`phoneName`): its card's, else, started straight from its flash image
// (no card of its own: the desktop app's `ngfxe-desktop IMAGE`), the name a new phone of that image would get.

import { describe, expect, it } from "vitest";

import { started } from "../test/harness";
import { newPhoneName, phoneName } from "./phones";

describe("the running phone's name", () => {
  it("is its card's, else its image's as a new phone's, else none", async () => {
    const h = await started();
    const s = h.store.getState();
    expect(phoneName(s, "phone:everyday")).toBe("Everyday phone");
    const image = "dies/ab12-0100/r3/final.nor";
    expect(s.library?.phones.some((p) => p.key === image)).toBe(false);
    expect(phoneName(s, image)).toBe(newPhoneName(s, image));
    expect(phoneName(s, image)).toMatch(/^Demo Phone V 01\.00$/);
    expect(phoneName(s, "no such phone")).toBeNull();
  });
});
