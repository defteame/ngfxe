// SPDX-License-Identifier: MPL-2.0
// The bench's median, as the native bench's (`ab::median`): the mean of the middle two for an even count, NaN for none.

/** The median of the numbers `xs`. */
export function median(xs) {
  const s = [...xs].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  if (s.length === 0) return NaN;
  return s.length % 2 === 1 ? s[m] : (s[m - 1] + s[m]) / 2;
}
