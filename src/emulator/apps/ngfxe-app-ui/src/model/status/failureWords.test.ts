// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { beforeWords, capturesHint, failureHint } from "./failureWords";

describe("the words of a phone's failure", () => {
  it("say how long before it the capture was taken", () => {
    expect(beforeWords(0)).toBe("just before");
    expect(beforeWords(1499)).toBe("just before");
    expect(beforeWords(1500)).toBe("about 2 seconds before");
    expect(beforeWords(15_208)).toBe("about 15 seconds before");
    expect(beforeWords(89_000)).toBe("about 89 seconds before");
    expect(beforeWords(90_000)).toBe("about 2 minutes before");
    expect(failureHint(11_540)).toBe("You can start it again from about 12 seconds before.");
  });

  it("say how many captures are kept, and that an earlier version's are the person's to delete", () => {
    expect(capturesHint(false)).toBe("The phone as it was shortly before it failed. The newest two are kept.");
    expect(capturesHint(true)).toMatch(/kept; those from an earlier version stay until you delete them\.$/);
  });
});
