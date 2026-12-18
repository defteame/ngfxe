// SPDX-License-Identifier: MPL-2.0
// An import's report as the page takes it from its event (`../src/report.ts`): every count it carries, the media it kept
// beside their images among them (the 6230's NAND), by which a model's page says whether both flash memories came in.

import { describe, expect, it } from "vitest";

import { reportOf } from "../src/report.ts";

describe("an import's report", () => {
  it("keeps the media it kept beside their images, and names none where it kept none", () => {
    const again = {
      images: 0,
      phones: 0,
      left_out: [],
      notes: ["final.nor was already imported; its NAND was added"],
      media: 1,
    };
    expect(reportOf(again)).toEqual(again);
    expect(reportOf({ images: 1, phones: 0, left_out: [], notes: [] })).toEqual({
      images: 1,
      phones: 0,
      left_out: [],
      notes: [],
    });
  });
});
