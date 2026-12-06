// SPDX-License-Identifier: MPL-2.0
// Pinned test cases kept as JSON beside their test, read back, or written again under `WRITE_CASES=1`.
import { existsSync, readFileSync, writeFileSync } from "node:fs";

/** Whether this run writes the cases instead of holding the code to them. */
export const WRITING = process.env.WRITE_CASES === "1";

/** JSON with two-space indents and each list of plain values on one line. */
function casesJson(value: unknown): string {
  const text = JSON.stringify(value, null, 2).replace(
    /\[\n\s+([^[\]{}]*?)\n\s+\]/g,
    (_, inner: string) => `[${inner.split(/,\n\s+/).join(", ")}]`,
  );
  return `${text}\n`;
}

/** The cases pinned in `file`; an empty object when this run writes them. */
export function readCases(file: string): unknown {
  if (WRITING && !existsSync(file)) return {};
  return JSON.parse(readFileSync(file, "utf8"));
}

/** Writes the cases to `file` when this run writes them. */
export function writeCases(file: string, value: unknown): void {
  if (WRITING) writeFileSync(file, casesJson(value));
}
