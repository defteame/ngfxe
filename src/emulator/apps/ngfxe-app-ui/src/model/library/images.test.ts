// SPDX-License-Identifier: MPL-2.0
// A model's images in one list: pre-built first, then built from firmware, then imported, newest first in each; a
// firmware's words split into its version and its date.

import { describe, expect, it } from "vitest";

import type { ImageOfferRow, ImageCard } from "../../core/types";
import { changedBy, imageEntries, imagesBefore, kindOf, versionOf } from "./images";

const image = (key: string, firmware: string, source: ImageCard["source"], build = ""): ImageCard => ({
  key,
  model: "Demo Phone (AB-12)",
  product: "AB-12",
  board: "ab12-0100",
  revision: "HWID 0100",
  firmware,
  source,
  size: 16_777_216,
  sha256: "0".repeat(64),
  build,
  used_by: [],
  whole: true,
});

const row = (id: string, firmware: string, build: string, key: string | null): ImageOfferRow => ({
  id,
  build,
  firmware,
  revision: "HWID 0100",
  board: "ab12-0100",
  hwid: null,
  size: 16_777_216,
  download: 6_000_000,
  made: "",
  state: "",
  note: null,
  notes: "",
  fits: true,
  action: key === null ? "download" : "power_on",
  key,
});

describe("a model's images", () => {
  it("are the registry's first, then built from firmware, then imported, newest first in each", () => {
    const rows = [
      row("r100", "V 01.00 (01-01-26)", "ab12-0100", "dies/ab12-0100/r3/final.nor"),
      row("r110", "V 01.10 (01-03-26)", "ab12-0110", null),
    ];
    const images = [
      image("dies/ab12-0100/r3/final.nor", "V 01.00", "ready_made", "ab12-0100"),
      image("images/a.nor", "V 03.00", "file"),
      image("dies/ab12-0110-bare/r3/final.nor", "V 01.10", "built", "ab12-0110-bare"),
      image("images/b.nor", "V 04.00", "file"),
      image("dies/ab12-0050/r1/final.nor", "V 00.50", "cache"),
    ];
    const list = imageEntries(rows, images);
    expect(list.map((e) => [e.kind, e.version, e.date, e.key])).toEqual([
      ["premade", "V 01.10", "01-03-26", null],
      ["premade", "V 01.00", "01-01-26", "dies/ab12-0100/r3/final.nor"],
      ["built", "V 01.10", "", "dies/ab12-0110-bare/r3/final.nor"],
      ["imported", "V 04.00", "", "images/b.nor"],
      ["imported", "V 03.00", "", "images/a.nor"],
      ["imported", "V 00.50", "", "dies/ab12-0050/r1/final.nor"],
    ]);
    // each image in one row only
    expect(new Set(list.map((e) => e.id)).size).toBe(list.length);
  });

  it("say where an image came from by its source", () => {
    expect(kindOf(image("k", "V 1", "ready_made"))).toBe("premade");
    expect(kindOf(image("k", "V 1", "built"))).toBe("built");
    expect(kindOf(image("k", "V 1", "file"))).toBe("imported");
    expect(kindOf(image("k", "V 1", "cache"))).toBe("imported");
  });

  it("read a firmware's version and its date", () => {
    expect(versionOf("V 06.34 (31-01-05)")).toEqual({ version: "V 06.34", date: "31-01-05" });
    expect(versionOf("V 04.08")).toEqual({ version: "V 04.08", date: "" });
    expect(versionOf("unknown.bin")).toEqual({ version: "unknown.bin", date: "" });
  });
});

describe("the images an import changed", () => {
  it("are those it brought and those a medium joined, the others not", () => {
    const before = imagesBefore([
      { key: "images/final.nor" },
      { key: "images/mine.nor" },
      { key: "images/both.nor", media: 8_650_752 },
    ]);
    const after = [
      // the 6230's NAND added to its NOR here already
      { key: "images/final.nor", media: 8_650_752 },
      { key: "images/mine.nor" },
      { key: "images/both.nor", media: 8_650_752 },
      { key: "images/new.nor" },
    ];
    expect(changedBy(before, after)).toEqual(["images/final.nor", "images/new.nor"]);
    expect(changedBy(before, [])).toEqual([]);
  });
});
