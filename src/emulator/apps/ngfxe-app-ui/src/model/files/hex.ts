// SPDX-License-Identifier: MPL-2.0
// Bytes as a hex dump: an offset, sixteen bytes and their characters a line.

/** The most bytes a preview shows as hex. */
export const HEX_MAX = 4096;

const WIDTH = 16;

export function hexDump(bytes: Uint8Array): string {
  const lines: string[] = [];
  for (let at = 0; at < bytes.length; at += WIDTH) {
    const row = [...bytes.subarray(at, at + WIDTH)];
    const hex = row.map((b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" ");
    const text = row.map((b) => (b >= 0x20 && b < 0x7f ? String.fromCharCode(b) : ".")).join("");
    lines.push(`${at.toString(16).toUpperCase().padStart(4, "0")}  ${hex.padEnd(3 * WIDTH - 1)}  ${text}`);
  }
  return lines.join("\n");
}
