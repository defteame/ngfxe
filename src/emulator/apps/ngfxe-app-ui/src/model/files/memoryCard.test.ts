// SPDX-License-Identifier: MPL-2.0

import { describe, expect, it } from "vitest";

import { cardFiles, cardSize, cardUse, cardUsed, filesSize, losesCard, memoryFree } from "./memoryCard";

describe("a memory card", () => {
  it("has the size it is sold by", () => {
    expect([32_112_640, 64_225_280, 128_450_560, 1 << 30].map(cardSize)).toEqual([
      "32 MB",
      "64 MB",
      "128 MB",
      "1024 MB",
    ]);
    expect(cardSize(undefined)).toBe("");
  });

  it("says what is used in tenths of a megabyte, never rounded up to its size, in kilobytes below a tenth", () => {
    expect([127_699_999, 127_960_000, 3_149_999, 100_000].map(cardUse)).toEqual([
      "127.6 MB",
      "127.9 MB",
      "3.1 MB",
      "0.1 MB",
    ]);
    expect([99_999, 14_336, 512, 40, 0].map(cardUse)).toEqual(["99.9 KB", "14.3 KB", "0.5 KB", "40 B", "0 KB"]);
    // of the size it is sold as, from its volume's room
    expect(cardUsed({ used: 127_699_999, size: 128_253_952 })).toBe("127.6 MB of 128 MB used");
    expect(cardUsed({ used: 0, size: 32_030_720 })).toBe("0 KB of 32 MB used");
  });

  it("says what its files take in tenths of a megabyte from 100 MB too, as its room", () => {
    expect([128_749_999, 99_950_000, 99_940_000, 999_940_000, 999_960_000, 3_149_999].map(filesSize)).toEqual([
      "128.7 MB",
      "100.0 MB",
      "99.9 MB",
      "999.9 MB",
      "1.0 GB",
      "3.1 MB",
    ]);
  });

  it("says the phone memory's room as the phone counts it, 1,024 bytes a kilobyte", () => {
    // a 7610 whose own screen says 7692 kB
    expect(memoryFree({ used: 0, size: 7_876_608 })).toBe("7.5 MB free");
    expect(memoryFree({ used: 9, size: 8 })).toBe("0.0 kB free");
    // a 6230 as its factory files leave it (6.0996), and with none (7.2012)
    expect(memoryFree({ used: 1_210_368, size: 7_606_272 })).toBe("6.1 MB free");
    expect(memoryFree({ used: 55_296, size: 7_606_272 })).toBe("7.2 MB free");
    expect(memoryFree({ used: 0, size: 1_048_576 })).toBe("1.0 MB free");
    expect(memoryFree({ used: 0, size: 55_296 })).toBe("54.0 kB free");
  });

  it("is deleted only where it was taken out and another takes its place", () => {
    const [both, inside, out] = [{ card: 1, out: 1 }, { card: 1 }, { out: 1 }];
    expect([losesCard("empty", both), losesCard(null, both), losesCard("out", both)]).toEqual([true, true, false]);
    expect([losesCard("empty", inside), losesCard("empty", out), losesCard(null, inside)]).toEqual([
      false,
      false,
      false,
    ]);
  });

  it("has a folder's files without the folder's own name", () => {
    const file = new File(["a"], "a.jpg");
    Object.defineProperty(file, "webkitRelativePath", { value: "Holiday/Day 1/a.jpg" });
    expect(cardFiles("folder", [file])[0]?.path).toBe("Day 1/a.jpg");
    expect(cardFiles("files", [file])[0]?.path).toBe("a.jpg");
  });
});
