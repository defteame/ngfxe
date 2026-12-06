// SPDX-License-Identifier: MPL-2.0
// An import's report in the page's words.

import { describe, expect, it } from "vitest";

import type { ImportReport } from "../../core/types";
import { importWords, leftOutWords } from "./importWords";

const report = (r: Partial<ImportReport>): ImportReport => ({ images: 0, phones: 0, left_out: [], notes: [], ...r });
const JAR = { name: "Poly3D.jar", why: "a Java app: install it on a running phone (Phone › Install content…)" };

describe("an import's words", () => {
  it("counts what it imported", () => {
    expect(importWords(report({ images: 2 }))).toBe("2 flash images imported");
    expect(importWords(report({ images: 1, phones: 1 }))).toBe("1 flash image and 1 phone instance imported");
    expect(importWords(report({}))).toBe("Nothing new to import");
  });

  it("says the host's notes as it says them", () => {
    expect(importWords(report({ phones: 3, notes: ["a.zip: not a phone"] }))).toBe(
      "3 phone instances imported · a.zip: not a phone",
    );
  });

  it("names each file left out with why, the first three, and counts the rest", () => {
    expect(leftOutWords(JAR)).toBe(
      "Poly3D.jar not imported: a Java app: install it on a running phone (Phone › Install content…)",
    );
    expect(importWords(report({ left_out: [JAR] }))).toBe(leftOutWords(JAR));
    expect(importWords(report({ images: 1, left_out: [JAR] }))).toBe(`1 flash image imported · ${leftOutWords(JAR)}`);
    const left = ["a", "b", "c", "d", "e"].map((n) => ({ name: `${n}.txt`, why: "not a flash image" }));
    expect(importWords(report({ left_out: left }))).toBe(
      [...left.slice(0, 3).map(leftOutWords), "2 more files not imported"].join(" · "),
    );
  });
});
