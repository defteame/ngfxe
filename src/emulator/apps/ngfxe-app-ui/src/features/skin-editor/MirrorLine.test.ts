// SPDX-License-Identifier: MPL-2.0
// The mirror line's count of what mirrors on a view, in words with real plurals; nothing where nothing mirrors.

import { describe, expect, it } from "vitest";

import { countWords } from "./MirrorLine";

describe("the mirror line's count", () => {
  it("says the pairs and the shapes their own mirror with real plurals, and nothing at none", () => {
    expect(countWords(9, 7)).toBe("Mirror: 9 pairs and 7 symmetric shapes");
    expect(countWords(1, 1)).toBe("Mirror: 1 pair and 1 symmetric shape");
    expect(countWords(0, 2)).toBe("Mirror: 2 symmetric shapes");
    expect(countWords(3, 0)).toBe("Mirror: 3 pairs");
    expect(countWords(0, 0)).toBeNull();
  });
});
