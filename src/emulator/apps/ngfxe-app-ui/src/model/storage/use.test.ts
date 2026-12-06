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
      "DSP translation cache",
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

  it("the desktop's: the core's kinds alone, no count", () => {
    const v = storageView(use, null);
    expect(v.rows.map((r) => r.id)).toEqual(["phones", "images", "dsp"]);
    expect(v.quota).toBeNull();
    expect(v.used).toBe(16_777_216 + 17_000_000 + 8_400_000);
  });
});
