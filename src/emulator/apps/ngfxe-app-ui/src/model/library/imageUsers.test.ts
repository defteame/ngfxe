// SPDX-License-Identifier: MPL-2.0
// What a firmware image's going means for the instances made from it: those that never ran have nothing but their
// image; the rest keep their own memory.

import { describe, expect, it } from "vitest";

import { imageUsers, notStarting } from "./imageUsers";

describe("a flash image's going, for its instances", () => {
  it("says a replacing cannot be undone and the instances keep their memory when none is fresh", () => {
    expect(imageUsers([])).toBe("This can't be undone; phone instances keep their memory.");
  });

  it("names the fresh ones a replacing starts from the registry's image", () => {
    expect(imageUsers(["Mine"])).toBe(
      "This can't be undone. Mine never ran and will start from the registry's flash image; the others keep their memory.",
    );
    expect(imageUsers(["A", "B"])).toBe(
      "This can't be undone. A, B never ran and will start from the registry's flash image; the others keep their memory.",
    );
  });

  it("names in one line the phones a removal leaves unable to start", () => {
    expect(notStarting(["Mine"])).toBe("1 phone instance can't start without it: Mine.");
    expect(notStarting(["A", "B"])).toBe("2 phone instances can't start without it: A, B.");
  });
});
