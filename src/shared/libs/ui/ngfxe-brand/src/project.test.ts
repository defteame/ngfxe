// SPDX-License-Identifier: MPL-2.0
// The other emulators the app lists (`./project.ts`'s `OTHER_EMULATORS`): the DCT-3 emulator today, made of the
// addresses the landing links to, so the two never part; each site's host the one its address names.

import { describe, expect, it } from "vitest";

import { DCT3_AUTHOR, DCT3_EMULATOR, DCT3_HOST, DCT3_SOURCE, OTHER_EMULATORS } from "./project";

describe("the other emulators", () => {
  it("are the DCT-3 emulator today, made of the landing's own addresses", () => {
    expect(OTHER_EMULATORS).toEqual([
      {
        name: "DCT-3 emulator",
        runs: "Nokia's DCT-3 phones, in your browser",
        author: DCT3_AUTHOR,
        site: DCT3_EMULATOR,
        siteHost: DCT3_HOST,
        source: DCT3_SOURCE,
        sourceHost: "GitHub",
      },
    ]);
    expect(DCT3_SOURCE).toBe("https://github.com/djr-747/nokia-dct3-emulator");
  });

  it("each go to an https address, the site's host the one its card names", () => {
    for (const e of OTHER_EMULATORS) {
      expect(new URL(e.site).protocol).toBe("https:");
      expect(new URL(e.site).host).toBe(e.siteHost);
      expect(new URL(e.source).protocol).toBe("https:");
    }
  });
});
