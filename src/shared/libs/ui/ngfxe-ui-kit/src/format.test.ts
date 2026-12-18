// SPDX-License-Identifier: MPL-2.0
// The kit's sizes, percentages and counts: powers of 1000, the exact count for a tooltip, the house's percentage, a
// count's noun.

import { describe, expect, it } from "vitest";

import { count, formatBytes, formatPercent, formatProgress, formatSize, sumAsShown } from "./format";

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

  it("says tenths from a hundred too where figures are read against their sum", () => {
    expect(formatSize(733_437_000, { tenths: true })).toBe("733.4 MB");
    expect(formatSize(127_600_000, { tenths: true })).toBe("127.6 MB");
    expect(formatSize(16 * 1024 * 1024, { tenths: true })).toBe("16.8 MB");
    expect(formatSize(512_000, { tenths: true })).toBe("512.0 KB");
    expect(formatSize(999, { tenths: true })).toBe("999 B");
    // kilobytes to a thousand, megabytes to ten thousand: the sum of rows in megabytes in megabytes too
    expect(formatSize(999_940, { tenths: true })).toBe("999.9 KB");
    expect(formatSize(999_960, { tenths: true })).toBe("1.0 MB");
    expect(formatSize(1_001_300_000, { tenths: true })).toBe("1,001.3 MB");
    expect(formatSize(9_999_940_000, { tenths: true })).toBe("9,999.9 MB");
    expect(formatSize(9_999_960_000, { tenths: true })).toBe("10.0 GB");
  });

  it("adds figures up as they read, so a total in tenths is the sum of the tenths shown", () => {
    const tenths = (b: number) => formatSize(b, { tenths: true });
    // each rounded down: read 16.8 and 50.1 (66.9), where their exact sum says 67.0
    const down = [16_849_000, 50_149_000] as const;
    expect(down.map(tenths)).toEqual(["16.8 MB", "50.1 MB"]);
    expect(tenths(down[0] + down[1])).toBe("67.0 MB");
    expect(tenths(sumAsShown(down))).toBe("66.9 MB");
    // each rounded up: read 16.9 and 50.1 (67.0), where their exact sum says 66.9
    const up = [16_860_000, 50_060_000] as const;
    expect(up.map(tenths)).toEqual(["16.9 MB", "50.1 MB"]);
    expect(tenths(up[0] + up[1])).toBe("66.9 MB");
    expect(tenths(sumAsShown(up))).toBe("67.0 MB");
    // a half rounds up, on the bytes themselves: the figure as the sum counts it
    expect(tenths(50_050_000)).toBe("50.1 MB");
    expect(sumAsShown([50_050_000])).toBe(50_100_000);
    // a few kilobytes beside megabytes add nothing to them; bytes beside bytes add as they are under a kilobyte, and to
    // the tenth of a kilobyte from one
    expect(tenths(sumAsShown([22_100_000, 5_700]))).toBe("22.1 MB");
    expect(sumAsShown([300, 400])).toBe(700);
    expect(tenths(sumAsShown([512, 600]))).toBe("1.1 KB");
    expect(sumAsShown([])).toBe(0);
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
