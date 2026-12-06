// SPDX-License-Identifier: MPL-2.0
// Sizes, percentages and counts for people: sizes in powers of 1000 (B, KB, MB, GB, TB), with the exact byte count
// where it helps (a tooltip: `16,777,216 bytes`); a percentage with a space before its sign (`100 %`); a count with its
// noun. The firmware studio keeps KiB and MiB (its `model/format.ts`), as do the catalogue and command-line output; it
// takes the exact count from here.

const UNITS = ["KB", "MB", "GB", "TB"] as const;

/** A size for people: `512 B`, `1.5 KB`, `16.8 MB`, `250 MB`, `1.2 GB` (powers of 1000; one decimal under 100 of the
 *  unit, whole from 100; rounded to the nearest). */
export function formatSize(bytes: number): string {
  const n = Math.max(0, Math.round(bytes));
  if (n < 1000) return `${n} B`;
  let v = n / 1000;
  let u = 0;
  // the next unit once the figure would round to a thousand of this one (999,960 bytes: 1.0 MB, not 1000 KB)
  while (v >= 999.5 && u < UNITS.length - 1) {
    v /= 1000;
    u++;
  }
  const shown = v < 99.95 ? v.toFixed(1) : Math.round(v).toString();
  return `${shown} ${UNITS[u] ?? "TB"}`;
}

/** The exact count, for a tooltip: `16,777,216 bytes`, `1 byte`. */
export function formatBytes(bytes: number): string {
  const n = Math.max(0, Math.round(bytes));
  return `${n.toLocaleString("en-US")} ${n === 1 ? "byte" : "bytes"}`;
}

/** A percentage in the house style: `100 %`, `34 %` (whole). */
export function formatPercent(value: number): string {
  return `${Math.round(value)} %`;
}

/** A transfer's progress: `4.2 MB of 12.1 MB (34 %)` (the share rounded down, so 100 % is the end alone). */
export function formatProgress(done: number, total: number): string {
  const share = total <= 0 ? 0 : Math.min(100, Math.floor((done * 100) / total));
  return `${formatSize(done)} of ${formatSize(total)} (${formatPercent(share)})`;
}

/** A count with its noun: `1 snapshot`, `3 snapshots`; `many` where the plural is not the noun with an `s`. */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}
