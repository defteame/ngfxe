// SPDX-License-Identifier: MPL-2.0
// A build's card in words, over the demo core's table.

import { describe, expect, it } from "vitest";

import { DEMO_SUPPORT } from "../../core/mock";
import { acceptAny, besideOf, buildsOf, dieIdOf, keptWords, revisionsText } from "./builds";
import { formsOf } from "./packageForms";
import { NOT_FULLY_TESTED, NOT_TESTED, NOT_TRIALLED } from "./variants";
import { where } from "./words";

const MODEL = DEMO_SUPPORT.models[0];
if (!MODEL) throw new Error("the demo's table has no model");
const HERE = where(false);

describe("the die a build writes", () => {
  it("is the build's, its variant's, and -bare without a product file where the build takes one", () => {
    expect(dieIdOf("ab12-0100", null, true)).toBe("ab12-0100");
    expect(dieIdOf("ab12-0100", null, false)).toBe("ab12-0100-bare");
    expect(dieIdOf("ab12-0100", "pack-e", false)).toBe("ab12-0100-pack-e-bare");
    // a build whose row names no product file (the 6230's) is made from its installer under its own id
    expect(dieIdOf("ab12-0100", null, false, false)).toBe("ab12-0100");
  });
});

describe("a build's card's words", () => {
  it("find the model's builds, none for a model the table does not have or no table", () => {
    expect(buildsOf(DEMO_SUPPORT, MODEL.product)).toBe(MODEL.builds);
    expect(buildsOf(DEMO_SUPPORT, "XX-0")).toEqual([]);
    expect(buildsOf(null, MODEL.product)).toEqual([]);
  });

  it("offer the picker the kinds a build takes and the archives people have them in, or every file", () => {
    expect(acceptAny([])).toBe("");
    const accept = acceptAny(formsOf(DEMO_SUPPORT.forms));
    if (accept !== "") expect(accept.endsWith(",.pm,.rar")).toBe(true);
  });

  it("say what a build kept: the tested image, another package's, another variant, phone software never run", () => {
    // the factory's own permanent memory: nothing said of it
    expect(keptWords(HERE, true, "installer")).toEqual(["Built: identical to the tested image.", null]);
    expect(keptWords(HERE, false, "product_file")[0]).toBe("Built in this browser.");
    expect(keptWords(HERE, false, "product_file")[1]).toBe("Its permanent memory is your product file's.");
    expect(keptWords(HERE, false, undefined, "Euro B")[0]).toBe(`Built in this browser: Euro B, ${NOT_TRIALLED}.`);
    expect(keptWords(HERE, false, undefined, "Euro B", "not_tested")[0]).toBe(`Built in this browser, ${NOT_TESTED}.`);
    expect(keptWords(HERE, true, "installer", undefined, "not_fully_tested")[0]).toBe(
      `Built in this browser, ${NOT_FULLY_TESTED}.`,
    );
    expect(keptWords(HERE, false, undefined)[1]).toBeNull();
    // a phone whose first start the build left to its person
    expect(keptWords(HERE, false, "installer", undefined, "not_tested", false, true)).toEqual([
      `Built in this browser, ${NOT_TESTED}.`,
      "At its first start the phone asks you its own questions, such as the time. That start takes longer than with " +
        "the tested image.",
    ]);
    // nothing made: the image here is already the one these files make
    expect(keptWords(HERE, true, "product_file", undefined, "not_fully_tested", true)).toEqual([
      "Already up to date.",
      null,
    ]);
  });

  it("name the files a build takes beside its package, needed while any build needs them", () => {
    for (const [role, need] of besideOf(MODEL.builds)) {
      expect(role).not.toBe("installer");
      expect(["needed", "optional"]).toContain(need);
    }
    expect(besideOf([])).toEqual([]);
  });

  it("say the revisions a build runs on only where the model has more than one", () => {
    const b = MODEL.builds[0];
    if (!b) throw new Error("the demo's model has no build");
    const words = revisionsText(DEMO_SUPPORT, MODEL.product, b);
    expect(words === "" ? MODEL.revisions.length <= 1 : words.startsWith("runs on ")).toBe(true);
    expect(revisionsText(null, MODEL.product, b)).toBe("");
  });
});
