// SPDX-License-Identifier: MPL-2.0
// A captured sound's words (`./takeWords.ts`): its time from its name's stamp (UTC), said in the person's own time with
// the date where not today; none for a name without a stamp; its length.

import { describe, expect, it } from "vitest";

import { capturedWords, lengthWords, takeAt } from "./takeWords";

describe("a captured sound's words", () => {
  it("reads when it was captured from its name's stamp, in UTC", () => {
    expect(takeAt("sound-lle-20261103-150001.wav")).toBe(Date.UTC(2026, 10, 3, 15, 0, 1));
    expect(takeAt("sound-lle-20261103-150001-2.wav")).toBe(Date.UTC(2026, 10, 3, 15, 0, 1));
    expect(takeAt("sound-lle-draft.wav")).toBeNull();
  });

  it("says the time alone today, the date too another day", () => {
    const at = new Date(2026, 10, 3, 15, 0, 1).getTime();
    expect(capturedWords(at, new Date(2026, 10, 3, 23, 59).getTime())).toBe("15:00:01");
    expect(capturedWords(at, new Date(2026, 11, 1, 9, 0).getTime())).toBe("3 Nov, 15:00:01");
    expect(lengthWords(2.04)).toBe("2.0 s");
  });
});
