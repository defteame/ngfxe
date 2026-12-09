// SPDX-License-Identifier: MPL-2.0
// A zip's files by its central directory, as any unzip reads it: a stored or deflated member's name and bytes, its
// CRC-32 held to them. For a zip written piece by piece, whose local headers give no sizes.
import { crc32, inflateRawSync } from "node:zlib";

export function zipEntries(zip) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end--;
  if (end < 0) throw new Error("no zip: no end of its directory");
  const out = [];
  let at = zip.readUInt32LE(end + 16);
  for (let i = 0; i < zip.readUInt16LE(end + 10); i++) {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error(`no entry at ${at}`);
    const method = zip.readUInt16LE(at + 10);
    const crc = zip.readUInt32LE(at + 16);
    const [packed, n, x, c] = [zip.readUInt32LE(at + 20), ...[28, 30, 32].map((o) => zip.readUInt16LE(at + o))];
    const local = zip.readUInt32LE(at + 42);
    const name = zip.toString("utf8", at + 46, at + 46 + n);
    const from = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const raw = zip.subarray(from, from + packed);
    const data = method === 0 ? raw : inflateRawSync(raw);
    if (crc32(data) >>> 0 !== crc) throw new Error(`${name}: its bytes are not its CRC's`);
    out.push({ name, data });
    at += 46 + n + x + c;
  }
  return out;
}
