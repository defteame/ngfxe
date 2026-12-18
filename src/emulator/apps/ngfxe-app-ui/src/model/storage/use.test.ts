// SPDX-License-Identifier: MPL-2.0
// *Storage…*'s rows: the core's kinds and the page's own, in one order, and the size used theirs, never the browser's
// count (which reads back as nearly 4 GiB where it went below zero).

import type { StorageUse } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import type { BrowserUse } from "../../core/types";
import { storageView } from "./use";

const use: StorageUse = {
  parts: [
    { kind: "images", bytes: 16_777_216, files: 3 },
    { kind: "phones", bytes: 17_000_000, files: 6 },
    { kind: "dsp", bytes: 8_400_000, files: 2 },
    { kind: "downloads", bytes: 0, files: 0 },
  ],
  leftovers: 0,
  leftover_files: 0,
  folders: [],
};

const browser = (usage: number | null, quota: number | null = 14_900_000_000): BrowserUse => ({
  usage,
  quota,
  sounds: 1_000_000,
  offline: 30_800_000,
  other: 0,
});

describe("Storage's rows", () => {
  it("lists each kind that holds anything, the page's own after the core's", () => {
    const v = storageView(use, browser(null));
    expect(v.rows.map((r) => r.label)).toEqual([
      "Phone instances",
      "Flash images",
      "Start-up cache",
      "Built-in sounds",
      "Offline files",
    ]);
    expect(v.used).toBe(16_777_216 + 17_000_000 + 8_400_000 + 1_000_000 + 30_800_000);
  });

  it("shows what the rows add up to as used, whatever the browser counts", () => {
    const sum = storageView(use, browser(null)).used;
    // a few megabytes the browser counts beside the files, a count under what is there (Chrome leaves out what a
    // handle wrote), and one read back as nearly 4 GiB (a count that went below zero): what is there, each time
    for (const usage of [sum + 2_000_000, 1_000, 4_078_500_000, 20_000_000_000]) {
      expect(storageView(use, browser(usage)).used).toBe(sum);
    }
  });

  it("a kind kept shows at 0 B where it holds nothing (the start-up cache just cleared)", () => {
    const none: StorageUse = { ...use, parts: use.parts.filter((p) => p.kind !== "dsp") };
    expect(storageView(none, null).rows.map((r) => r.id)).toEqual(["phones", "images"]);
    const kept = storageView(none, null, ["dsp"]);
    expect(kept.rows.map((r) => [r.id, r.bytes])).toEqual([
      ["phones", 17_000_000],
      ["images", 16_777_216],
      ["dsp", 0],
    ]);
    // one that holds something is not doubled
    expect(storageView(use, null, ["dsp"]).rows.filter((r) => r.id === "dsp")).toHaveLength(1);
  });

  it("shows the start-up cache only where something is stored there", () => {
    // no session writes a store: an empty start-up cache is no row; one holding what an earlier build wrote is a row
    // of its size (the same bytes the core counts among the leftovers)
    const dsp = (bytes: number, files: number): StorageUse => ({
      ...use,
      parts: use.parts.map((p) => (p.kind === "dsp" ? { ...p, bytes, files } : p)),
    });
    expect(storageView(dsp(0, 0), null).rows.some((r) => r.id === "dsp")).toBe(false);
    expect(storageView(dsp(4_000, 1), null).rows.find((r) => r.id === "dsp")?.bytes).toBe(4_000);
  });

  it("the desktop's: the core's kinds alone, no count", () => {
    const v = storageView(use, null);
    expect(v.rows.map((r) => r.id)).toEqual(["phones", "images", "dsp"]);
    expect(v.quota).toBeNull();
    expect(v.used).toBe(16_777_216 + 17_000_000 + 8_400_000);
  });
});
