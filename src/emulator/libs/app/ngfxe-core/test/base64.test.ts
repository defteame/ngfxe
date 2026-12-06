// SPDX-License-Identifier: MPL-2.0
// Bytes in base64 (../src/skins.ts): RFC 4648's vectors, a run longer than one chunk, and a blob's bytes alike.

import { expect, test } from "vitest";

import { base64Of, base64OfBytes } from "../src/skins.ts";

const bytes = (text: string) => new TextEncoder().encode(text);

test("RFC 4648's vectors", () => {
  const cases: [string, string][] = [
    ["", ""],
    ["f", "Zg=="],
    ["fo", "Zm8="],
    ["foo", "Zm9v"],
    ["foob", "Zm9vYg=="],
    ["fooba", "Zm9vYmE="],
    ["foobar", "Zm9vYmFy"],
  ];
  for (const [plain, coded] of cases) expect(base64OfBytes(bytes(plain))).toBe(coded);
});

test("a run longer than one chunk, and a blob's bytes, as Node's encoder has them", async () => {
  const long = Uint8Array.from({ length: 0x8000 * 2 + 5 }, (_, i) => (i * 7) & 0xff);
  const want = Buffer.from(long).toString("base64");
  expect(base64OfBytes(long)).toBe(want);
  expect(await base64Of(new Blob([long]))).toBe(want);
});
