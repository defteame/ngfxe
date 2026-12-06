// SPDX-License-Identifier: MPL-2.0
// A package's container as the demo core writes one: a stored zip of its files that reads back as written, each file's
// CRC-32 the standard one, the same bytes for the same files, and a text that is no such zip read as none.

import { describe, expect, it } from "vitest";

import { crc32, readStoredZip, storedZip } from "./mockZip";

const enc = new TextEncoder();
const dec = new TextDecoder();

describe("the demo's stored zip", () => {
  it("gives each file the standard CRC-32", () => {
    expect(crc32(enc.encode("123456789"))).toBe(0xcbf43926);
    expect(crc32(new Uint8Array())).toBe(0);
  });

  it("reads back the files it was given, in their order, and writes the same bytes for the same files", () => {
    const files = [
      { name: "skin.json", bytes: enc.encode('{"schema":"ngfxe.skin/5"}\n') },
      { name: "front.svg", bytes: enc.encode('<svg xmlns="http://www.w3.org/2000/svg"/>') },
      { name: "empty.txt", bytes: new Uint8Array() },
    ];
    const zip = storedZip(files);
    // a zip's first local header and its end of central directory, the three files counted
    expect([...zip.subarray(0, 4)]).toEqual([0x50, 0x4b, 0x03, 0x04]);
    expect([...zip.subarray(zip.length - 22, zip.length - 18)]).toEqual([0x50, 0x4b, 0x05, 0x06]);
    expect(zip[zip.length - 12]).toBe(3);
    const back = readStoredZip(zip);
    expect(back?.map((f) => [f.name, dec.decode(f.bytes)])).toEqual(files.map((f) => [f.name, dec.decode(f.bytes)]));
    expect(storedZip(files)).toEqual(zip);
  });

  it("reads a text that is no stored zip, or one whose bytes its CRC does not hold, as none", () => {
    expect(readStoredZip(enc.encode("demo-svg"))).toBeNull();
    const zip = storedZip([{ name: "a.txt", bytes: enc.encode("abc") }]);
    const bad = zip.slice();
    bad[30 + "a.txt".length] = "x".charCodeAt(0);
    expect(readStoredZip(bad)).toBeNull();
  });
});
