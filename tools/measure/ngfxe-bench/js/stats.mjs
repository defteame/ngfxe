// SPDX-License-Identifier: MPL-2.0
// What the bench makes of a run's numbers and reports. The median is the native bench's (`ab::median`): the mean of the
// middle two for an even count, NaN for none.

/** The median of the numbers `xs`. */
export function median(xs) {
  const s = [...xs].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  if (s.length === 0) return NaN;
  return s.length % 2 === 1 ? s[m] : (s[m - 1] + s[m]) / 2;
}

/** The lines of the MCU translator's `report` that count its runs, without their label: one, or one for User's code and
 *  one for the privileged modes' (the 7610 and the 6600). Its first line where none counts any; none without a report. */
export function runLines(report) {
  const lines = (report ?? "")
    .split(/\r?\n/)
    .map((l) => l.replace(/^mcuxlat\s+/, ""))
    .filter((l) => l !== "");
  const runs = lines.filter((l) => /\d+ run\(s\) over \d+ instruction\(s\)/.test(l));
  return runs.length > 0 ? runs : lines.slice(0, 1);
}
