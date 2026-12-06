// SPDX-License-Identifier: MPL-2.0
// The DSP the page starts with: the phone's own DSP code unless the address or this browser's kept choice says
// otherwise.

import { describe, expect, it } from "vitest";

import { DEFAULT_DSP, dspOf } from "./dsp";

describe("the DSP the page starts with", () => {
  it("is the phone's own DSP code unless the address asks or this browser kept a choice; a kept stand-in stands", () => {
    // a first visit: nothing kept, nothing asked
    expect(dspOf("", null)).toBe("lle");
    expect(DEFAULT_DSP).toBe("lle");
    // a person's kept choice stands, either way
    expect(dspOf("", "hle")).toBe("hle");
    expect(dspOf("", "lle")).toBe("lle");
    // a kept value that is no choice reads as none
    expect(dspOf("", "shadow")).toBe("lle");
    expect(dspOf("", "")).toBe("lle");
    // the address over what is kept (the tests', the start page's way to the stand-in)
    expect(dspOf("?dsp=hle", "lle")).toBe("hle");
    expect(dspOf("?dsp=lle", "hle")).toBe("lle");
    expect(dspOf("?dsp=fast", "hle")).toBe("hle");
  });
});
