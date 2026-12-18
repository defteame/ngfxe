// SPDX-License-Identifier: MPL-2.0
// The power key: a phone's own key for it, or the key its board gives the power key's function (the Nokia 1600's End).

import { describe, expect, it } from "vitest";

import { barFace } from "../../test/skins";
import { hasPowerKey } from "./keys";

describe("the power key", () => {
  it("is the key whose function it is, whatever its name", () => {
    expect(hasPowerKey(barFace(128, 128, [], ["power", "send"]))).toBe(true);
    const end = { ...barFace(128, 128, [], ["send", "end"]), functions: [[], ["power" as const]] };
    expect(hasPowerKey(end)).toBe(true);
    expect(hasPowerKey(barFace(128, 128, [], ["send", "end"]))).toBe(false);
  });
});
