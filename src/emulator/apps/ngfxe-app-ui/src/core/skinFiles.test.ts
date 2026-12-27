// SPDX-License-Identifier: MPL-2.0
// A built-in skin's files asked with their package's sum, and the sums the build puts into the page.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { SKINS_VARIABLE, skinSums } from "../../build/skins.ts";
import { builtinFileUrl } from "./skinFiles";

const BASE = "https://app.example/app/";

describe("a built-in skin's files", () => {
  it("are asked with their package's sum, and as they are where the build has none", () => {
    const sums = { "ab-01": "4c4a92f610" };
    expect(builtinFileUrl("ab-01", "front.webp", BASE, sums)).toBe(
      "https://app.example/app/skins/ab-01/front.webp?4c4a92f610",
    );
    expect(builtinFileUrl("ab-01", "card/front.webp", BASE, sums)).toBe(
      "https://app.example/app/skins/ab-01/card/front.webp?4c4a92f610",
    );
    expect(builtinFileUrl("ab-02", "front.webp", BASE, sums)).toBe("https://app.example/app/skins/ab-02/front.webp");
    expect(builtinFileUrl("ab-01", "front.webp", BASE)).toBe("https://app.example/app/skins/ab-01/front.webp");
  });

  it("move their package's sum, and no other's, with any byte or name, a small copy's too", () => {
    const dir = mkdtempSync(join(tmpdir(), "ngfxe-skins-"));
    try {
      for (const id of ["ab-01", "ab-02"]) {
        mkdirSync(join(dir, id, "card"), { recursive: true });
        for (const f of ["skin.json", "front.webp", "card/front.webp"]) writeFileSync(join(dir, id, f), `${id} ${f}`);
      }
      const first = skinSums(dir);
      expect(Object.keys(first)).toEqual(["ab-01", "ab-02"]);
      for (const sum of Object.values(first)) expect(sum).toMatch(/^[0-9a-f]{10}$/);
      expect(skinSums(dir)).toEqual(first);
      const seen = new Set([first["ab-01"]]);
      for (const f of ["skin.json", "front.webp", "card/front.webp", "back.webp"]) {
        writeFileSync(join(dir, "ab-01", f), "another");
        const now = skinSums(dir);
        expect(now["ab-02"], f).toBe(first["ab-02"]);
        expect(seen.has(now["ab-01"]), f).toBe(false);
        seen.add(now["ab-01"]);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("have no sums where no folder is named, and a folder without a package is refused", () => {
    expect(SKINS_VARIABLE).toBe("NGFXE_UI_SKINS");
    expect(skinSums("")).toEqual({});
    const dir = mkdtempSync(join(tmpdir(), "ngfxe-skins-"));
    try {
      expect(() => skinSums(dir)).toThrow(/no skin package/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
