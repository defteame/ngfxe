// SPDX-License-Identifier: MPL-2.0
// A firmware image's name: *firmware · revision* on its model's page, the model before it elsewhere, a variant by its
// name, and a file no model identifies by its file's name (a die by its build).

import { describe, expect, it } from "vitest";

import { DEMO_SUPPORT } from "../../core/mock";
import type { ImageCard } from "../../core/types";
import { imageName, snapshotImageName } from "./imageName";
import { firmwareOf } from "./models";

const CARD: ImageCard = {
  key: "images/rh20-v0408.nor",
  model: "Demo phone (AB-12)",
  product: "AB-12",
  board: "ab12",
  revision: "HWID 0901",
  firmware: "V 04.08",
  source: "file",
  size: 16_777_216,
  sha256: "",
  build: "",
  used_by: [],
  whole: true,
};

describe("a flash image's name", () => {
  it("is its firmware and revision on its model's page, its model before them elsewhere", () => {
    expect(imageName(CARD, true)).toBe("V 04.08 · HWID 0901");
    expect(imageName(CARD)).toBe("Demo phone (AB-12) · V 04.08 · HWID 0901");
    expect(imageName({ ...CARD, revision: "" }, true)).toBe("V 04.08");
  });

  it("is the phone's and the snapshot's names for a snapshot's, without what no file name takes", () => {
    expect(snapshotImageName("My 6220", "Snapshot of 2026-09-30 14:13 UTC")).toBe(
      "My 6220 Snapshot of 2026-09-30 14-13 UTC.nor",
    );
    expect(snapshotImageName("Мій / 6220", "..|a?")).toBe("Мій - 6220 ..-a-.nor");
    expect(snapshotImageName("", "")).toBe("image.nor");
  });

  it("names a variant other than the reference one, and a file no model identifies by its file", () => {
    expect(imageName({ ...CARD, variant: { name: "Euro B", trial: "not_trialled" } }, true)).toBe(
      "V 04.08 · Euro B · HWID 0901",
    );
    expect(imageName({ ...CARD, product: "", key: "dropped/odd.bin" })).toBe("odd.bin");
  });

  it("names a die cache's die no model identifies by its build, every die's file being final.nor", () => {
    expect(imageName({ ...CARD, product: "", key: "dies/zz99-0100/r1/final.nor", build: "zz99-0100" })).toBe(
      "zz99-0100",
    );
  });
});

describe("a firmware's version", () => {
  it("is spelled as the factory spells it, its build's card's spelling, on every page", () => {
    // a registered version: as the table names its build, the date kept
    expect(firmwareOf(DEMO_SUPPORT, "ab12-0110-bare", "V b1.10 01-02-04")).toBe("V 01.10 01-02-04");
    // a version no build registers, built here: the version its die id was made of, a variant's too
    expect(firmwareOf(DEMO_SUPPORT, "rh20-v0407-bare", "V a4.07")).toBe("V 04.07");
    expect(firmwareOf(DEMO_SUPPORT, "rh20-v0407-0510960", "V a4.07 12-03-04")).toBe("V 04.07 12-03-04");
    expect(firmwareOf(null, "rh20-v03110", "V 3.110")).toBe("V 03.110");
    // the same version imported, no build named: the phone's spelling by the factory's rule
    expect(firmwareOf(DEMO_SUPPORT, "", "V a4.07")).toBe("V 04.07");
    expect(imageName({ ...CARD, firmware: "V a4.07" }, true, DEMO_SUPPORT)).toBe("V 04.07 · HWID 0901");
  });

  it("keeps a spelling the factory's rule does not read as it is", () => {
    expect(firmwareOf(DEMO_SUPPORT, "", "V 7.0642.0ch")).toBe("V 7.0642.0ch");
    expect(firmwareOf(DEMO_SUPPORT, "rm1-p0123abcd", "V a12345.1")).toBe("V a12345.1");
    expect(firmwareOf(DEMO_SUPPORT, "", "?")).toBe("?");
  });
});
