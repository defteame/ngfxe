// SPDX-License-Identifier: MPL-2.0
// The kit's sizes, percentages and counts: powers of 1000, the exact count for a tooltip, the house's percentage, a
// count's noun.

import { describe, expect, it } from "vitest";

import { count, formatBytes, formatPercent, formatProgress, formatSize } from "./format";

describe("the kit's sizes", () => {
  it("says a size in powers of 1000, one decimal under a hundred of the unit", () => {
    expect(formatSize(0)).toBe("0 B");
    expect(formatSize(999)).toBe("999 B");
    expect(formatSize(1000)).toBe("1.0 KB");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(5 * 1024 + 100)).toBe("5.2 KB");
    expect(formatSize(512_000)).toBe("512 KB");
    expect(formatSize(16 * 1024 * 1024)).toBe("16.8 MB");
    expect(formatSize(5_872_026)).toBe("5.9 MB");
    expect(formatSize(250_000_000)).toBe("250 MB");
    expect(formatSize(1_288_490_188)).toBe("1.3 GB");
    expect(formatSize(10 * 1024 ** 3)).toBe("10.7 GB");
    expect(formatSize(-5)).toBe("0 B");
  });

  it("moves to the next unit rather than say a thousand of one", () => {
    expect(formatSize(999_960)).toBe("1.0 MB");
    expect(formatSize(999_400)).toBe("999 KB");
    expect(formatSize(99_960)).toBe("100 KB");
  });

  it("gives the exact count for a tooltip", () => {
    expect(formatBytes(16_777_216)).toBe("16,777,216 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(0)).toBe("0 bytes");
  });

  it("says a percentage and a transfer in the house style", () => {
    expect(formatPercent(100)).toBe("100 %");
    expect(formatPercent(33.6)).toBe("34 %");
    expect(formatProgress(4_200_000, 12_100_000)).toBe("4.2 MB of 12.1 MB (34 %)");
    expect(formatProgress(5, 0)).toBe("5 B of 0 B (0 %)");
    expect(formatProgress(12_100_000, 12_100_000)).toBe("12.1 MB of 12.1 MB (100 %)");
  });
});

describe("the kit's counts", () => {
  it("gives a count its noun, singular for one alone", () => {
    expect(count(1, "snapshot")).toBe("1 snapshot");
    expect(count(0, "snapshot")).toBe("0 snapshots");
    expect(count(3, "entry", "entries")).toBe("3 entries");
  });
});
