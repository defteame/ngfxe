// SPDX-License-Identifier: MPL-2.0
// The marks a family's images carry at their head (./generated/family-marks.json, gen ts's from the firmware's header
// rule), as a page tells such an image before today's modules, which read none of them, are asked: the TIKU family's
// two header marks and the WD2 family's two boot block marks, on synthetic heads (no firmware).

import { describe, expect, it } from "vitest";

import { FAMILIES, FAMILY_HEAD, familiesOffered, familyOfFiles, familyOfHead, nandOf } from "../src/families.ts";
import marks from "../src/generated/family-marks.json" with { type: "json" };

/** A head of `size` erased bytes with the TIKU header's marks laid as given: `7E AD 1B B6` at `+0x100`, `KaeP` at
 *  `+0x128`. */
function head(size: number, magic: boolean, mark: boolean): Uint8Array<ArrayBuffer> {
  const b = new Uint8Array(size).fill(0xff);
  if (magic) b.set([0x7e, 0xad, 0x1b, 0xb6], 0x100);
  if (mark)
    b.set(
      Array.from("KaeP", (c) => c.charCodeAt(0)),
      0x128,
    );
  return b;
}

/** A head of `size` erased bytes with the WD2 boot block's marks laid as given: the ROM header's base `0x50000000` at
 *  `+0x8C`, the core ROM's digest entry from `0x50009000` at `+0x8F18`. */
function wd2Head(size: number, base: boolean, entry: boolean): Uint8Array<ArrayBuffer> {
  const b = new Uint8Array(size).fill(0xff);
  if (base) b.set([0x00, 0x00, 0x00, 0x50], 0x8c);
  if (entry) b.set([0x00, 0x90, 0x00, 0x50], 0x8f18);
  return b;
}

/** A file of `bytes` named `name`. */
function file(name: string, bytes: Uint8Array<ArrayBuffer>): File {
  return new File([bytes], name);
}

describe("the families a page offers", () => {
  it("are those whose flag is on, in the catalogue's order", () => {
    expect(familiesOffered(() => true)).toEqual(FAMILIES);
    expect(familiesOffered(() => false)).toEqual([]);
    expect(familiesOffered((f) => f === "models.early").map((f) => f.name)).toEqual(["tiku", "wd2", "upp-omap1"]);
  });

  it("say what a model's second flash memory holds, null for a model of one", () => {
    expect(nandOf("RH-12")).toBe("gallery");
    expect(nandOf("RA-2")).toBe("system");
    expect(nandOf("RH-51")).toBeNull();
    expect(nandOf("RH-20")).toBeNull();
  });
});

describe("the marks a family's images carry at their head", () => {
  it("are each family's, read to the last mark's end", () => {
    for (const f of marks.families) expect(FAMILIES.map((x) => x.name)).toContain(f.family);
    expect(FAMILY_HEAD).toBe(0x8f1c);
  });

  it("tell a TIKU image by both of its header's marks, and nothing by one alone", () => {
    expect(familyOfHead(head(0x1000, true, true))).toBe("tiku");
    expect(familyOfHead(head(0x12c, true, true))).toBe("tiku");
    expect(familyOfHead(head(0x1000, true, false))).toBeNull();
    expect(familyOfHead(head(0x1000, false, true))).toBeNull();
    expect(familyOfHead(head(0x1000, false, false))).toBeNull();
    // a head cut before the second mark's end
    expect(familyOfHead(head(0x12c, true, true).subarray(0, 0x12b))).toBeNull();
  });

  it("tell a WD2 die by both of its boot block's marks, and nothing by one alone", () => {
    expect(familyOfHead(wd2Head(0x9000, true, true))).toBe("wd2");
    expect(familyOfHead(wd2Head(FAMILY_HEAD, true, true))).toBe("wd2");
    expect(familyOfHead(wd2Head(0x9000, true, false))).toBeNull();
    expect(familyOfHead(wd2Head(0x9000, false, true))).toBeNull();
    expect(familyOfHead(wd2Head(FAMILY_HEAD, true, true).subarray(0, FAMILY_HEAD - 1))).toBeNull();
  });

  it("find the family of a picked die among its files, and none among others", async () => {
    const nor = file("final.nor", head(0x2000, true, true));
    const nand = file("final.nand", head(0x2000, false, false));
    const stamp = file("stamp.json", new TextEncoder().encode('{"schema":"ngfxe.factory.stamp/1"}'));
    expect(await familyOfFiles([stamp, nand, nor])).toBe("tiku");
    // under any name: the bytes say
    expect(await familyOfFiles([file("mine.bin", head(0x2000, true, true))])).toBe("tiku");
    expect(await familyOfFiles([nand, stamp, file("other.nor", head(0x2000, false, false))])).toBeNull();
    expect(await familyOfFiles([])).toBeNull();
    // a WD2 die among a TIKU die's files: the first named `.nor` says
    expect(await familyOfFiles([file("die.nor", wd2Head(0x9000, true, true)), nand])).toBe("wd2");
  });

  it("pass over a file the browser will not read", async () => {
    const refused = file("final.nor", head(0x2000, true, true));
    refused.slice = () => {
      const b = new Blob([]);
      b.arrayBuffer = () => Promise.reject(new Error("NotReadableError"));
      return b;
    };
    expect(await familyOfFiles([refused])).toBeNull();
    expect(await familyOfFiles([refused, file("final.nor", head(0x2000, true, true))])).toBe("tiku");
  });
});
