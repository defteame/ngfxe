// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { folderNameWrong } from "./folders";

describe("a new folder's name on a memory card", () => {
  it("is taken whatever its case, by a file or a folder", () => {
    const taken = ["Holiday", "Lake.jpg"];
    const said = "There is a file or folder with this name already.";
    expect(folderNameWrong("holiday ", taken)).toBe(said);
    expect(folderNameWrong("LAKE.JPG", taken)).toBe(said);
    expect(folderNameWrong("Holidays", taken)).toBeNull();
    expect(folderNameWrong("", taken)).toBeNull();
  });

  it("has nothing in it that a card can't have in a name", () => {
    for (const c of '"*/:<>?\\|') expect(folderNameWrong(`a${c}b`, []), c).toMatch(/^A name can't have any of these/);
    expect(folderNameWrong("Tom & Ann's, 2004 (one)", [])).toBeNull();
  });
});
