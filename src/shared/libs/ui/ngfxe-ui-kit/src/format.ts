// SPDX-License-Identifier: MPL-2.0
// Sizes, percentages and counts for people: sizes in powers of 1000 (B, KB, MB, GB, TB), with the exact byte count
// where it helps (a tooltip: `16,777,216 bytes`); a percentage with a space before its sign (`100 %`); a count with its
// noun. The firmware studio keeps KiB and MiB (its `model/format.ts`), as do the catalogue and command-line output; it
// takes the exact count from here.

const UNITS = ["KB", "MB", "GB", "TB"] as const;

/** A size for people: `512 B`, `1.5 KB`, `16.8 MB`, `250 MB`, `1.2 GB` (powers of 1000; one decimal under 100 of the
 *  unit, whole from 100; rounded to the nearest). `tenths`: one decimal from 100 too, and megabytes up to 9,999.9
 *  (`733.4 MB`, `1,001.3 MB`), where figures are read against their sum in one unit (Storage's rows and the size they
 *  add up to). */
export function formatSize(bytes: number, { tenths = false }: { tenths?: boolean } = {}): string {
  const n = Math.max(0, Math.round(bytes));
  if (n < 1000) return `${n} B`;
  if (tenths) {
    const t = inTenths(n);
    const shown = (t.tenths / 10).toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    return `${shown} ${UNITS[t.u] ?? "TB"}`;
  }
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

/** `n` bytes (a whole number, a thousand or more) in tenths as `formatSize(…, { tenths: true })` says them: the unit
 *  (an index of `UNITS`: the next once the figure would round to a thousand of this one, megabytes to ten thousand)
 *  and its tenths, the nearest whole number of them (a half up), counted on the bytes themselves so the figure and a
 *  sum of figures round alike ([`sumAsShown`]). */
function inTenths(n: number): { u: number; tenths: number } {
  let v = n / 1000;
  let u = 0;
  while (v >= (UNITS[u] === "MB" ? 9_999.95 : 999.95) && u < UNITS.length - 1) {
    v /= 1000;
    u++;
  }
  return { u, tenths: Math.round(n / tenthBytes(u)) };
}

/** The bytes of a tenth of unit `u` (an index of `UNITS`): 100 for kilobytes, 100,000 for megabytes. */
function tenthBytes(u: number): number {
  return 10 ** (3 * u + 2);
}

/** The sum of `parts` as they read in tenths (`formatSize(…, { tenths: true })`), in bytes: each rounded to the tenth of
 *  the unit their sum is said in before they are added, so the total shown is what the figures shown add up to
 *  (16,849,000 and 50,149,000 bytes read 16.8 and 50.1 MB and add up to 66.9 MB, where their exact sum would say 67.0).
 *  A part in a smaller unit adds what it is to the nearest tenth of the sum's: a few kilobytes add nothing to
 *  megabytes. Under a kilobyte, bytes add as they are. */
export function sumAsShown(parts: readonly number[]): number {
  const whole = parts.map((b) => Math.max(0, Math.round(b)));
  const exact = whole.reduce((a, b) => a + b, 0);
  if (exact < 1000) return exact;
  const step = tenthBytes(inTenths(exact).u);
  return whole.reduce((a, b) => a + Math.round(b / step) * step, 0);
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
