// SPDX-License-Identifier: MPL-2.0
// The route table: which path segments a route takes, and which handler a path finds.
import { describe, expect, it } from "vitest";

import { isSegment, route } from "./routes.ts";

describe("a path's segments", () => {
  it("are names as the catalog writes them, never `..` nor one ending in a dot", () => {
    for (const name of ["dct4", "6610i-rm37", "lead.webp", "back-pink-original.tif", "RM-37", "parts.display"])
      expect(isSegment(name), name).toBe(true);
    // on Windows `dct4.` and `dct4 ` name `dct4`
    for (const name of ["", ".", "..", "dct4.", "lead.webp.", ".hidden", "-x", "a b", "a/b", "dct4 "])
      expect(isSegment(name), name).toBe(false);
  });
});

describe("the route table", () => {
  it("finds a route by its segments, with its params", () => {
    expect(route(["api", "status"])?.[1]).toEqual([]);
    expect(route(["api", "products", "ZA-1"])?.[1]).toEqual(["ZA-1"]);
    expect(route(["api", "hardware", "fm-one", "carriers"])?.[1]).toEqual(["fm-one"]);
    expect(route(["photo", "dct4", "a100-za1", "lead.webp"])?.[1]).toEqual(["dct4", "a100-za1", "lead.webp"]);
    expect(route(["file", "dct4", "family-tiku.md"])?.[1]).toEqual(["dct4", "family-tiku.md"]);
  });

  it("finds none for a segment too many or too few", () => {
    for (const parts of [
      ["api"],
      ["api", "status", "x"],
      ["api", "products"],
      ["api", "hardware", "fm-one"],
      ["photo", "dct4", "a100-za1"],
      ["photo", "dct4", "a100-za1", "x", "lead.webp"],
      ["file"],
      ["nothing"],
    ])
      expect(route(parts), parts.join("/")).toBeNull();
  });
});
