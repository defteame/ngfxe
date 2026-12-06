// SPDX-License-Identifier: MPL-2.0
// An instance's card in words: its DSP, and when it was last used.

import { describe, expect, it } from "vitest";

import { dspWord, lastUsed } from "./cardWords";

describe("an instance's card's words", () => {
  it("name its DSP", () => {
    expect(dspWord({ lle: true })).toBe("LLE DSP");
    expect(dspWord({ lle: false })).toBe("HLE DSP");
  });

  it("say when it was last used, or that it was before its start was kept, or not yet", () => {
    expect(lastUsed({ started: Date.now() / 1000, memory: true })).toBe("used today");
    expect(lastUsed({ started: 0, memory: true })).toBe("used before");
    expect(lastUsed({ started: 0, memory: false })).toBe("not used yet");
  });
});
