// SPDX-License-Identifier: MPL-2.0
// Tests the wording of a count with its noun, a verb that agrees with it, and a field's description.

import { describe, expect, it } from "vitest";

import { agree, count, plainDoc } from "./words.ts";

describe("the words for numbers", () => {
  it("a count with its noun, in the plural unless it is one", () => {
    expect(count(1, "product type")).toBe("1 product type");
    expect(count(1200, "product type")).toBe("1,200 product types");
    expect(count(2, "family", "families")).toBe("2 families");
  });
});

describe("a verb that agrees with a count", () => {
  it("takes the singular for one alone", () => {
    expect([0, 1, 2].map((n) => `${n} ${agree(n, "shows", "show")}`)).toEqual(["0 show", "1 shows", "2 show"]);
  });
});

describe("a field's description on screen", () => {
  it("drops the Markdown's links and code marks, and starts with a capital", () => {
    expect(plainDoc("its evidence tag ([A fact](#a-fact) lists them)")).toBe("Its evidence tag (A fact lists them)");
    expect(plainDoc("`spec.line`'s first statement's value")).toBe("spec.line's first statement's value");
    expect(plainDoc("")).toBe("");
  });
});
