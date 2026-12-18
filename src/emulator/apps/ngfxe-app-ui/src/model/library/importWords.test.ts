// SPDX-License-Identifier: MPL-2.0
// An import's report in the page's words.

import { describe, expect, it } from "vitest";

import type { ImportReport } from "../../core/types";
import { importWords, leftOutLines, leftOutWords } from "./importWords";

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
      "a.txt, b.txt and c.txt not imported: not a flash image · 2 more files not imported",
    );
  });

  it("says the files left out for one reason once, every one of them named (a 6230's two files)", () => {
    const why = "This is the Nokia 6230's flash image (RH-12). The 6230 isn't available in this version of ngfxe yet.";
    expect(
      importWords(
        report({
          left_out: [
            { name: "final.nor", why },
            { name: "final.nand", why },
          ],
        }),
      ),
    ).toBe(`final.nor and final.nand not imported: ${why}`);
    // reasons in the order the report first names them, each with its files
    expect(leftOutLines([{ name: "a.nor", why: "x" }, JAR, { name: "a.nand", why: "x" }]).lines).toEqual([
      "a.nor and a.nand not imported: x",
      leftOutWords(JAR),
    ]);
    expect(leftOutLines([]).lines).toEqual([]);
  });
});
