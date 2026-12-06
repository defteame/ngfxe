// SPDX-License-Identifier: MPL-2.0
// The Logs section's words: a count, a time, what is hidden, in the page's numbers (`1,284`).

export function countText(n: number): string {
  return Math.trunc(n).toLocaleString("en-US");
}

/** A line's badge: how many times it came. */
export function timesText(n: number): string {
  return `×${countText(n)}`;
}

/** A group's disclosure: the lines like its first. */
export function moreText(n: number): string {
  return `and ${countText(n)} more like it`;
}

/** `ms` of the page's clock as the local time of day, `HH:MM:SS`. */
export function timeText(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

/** The line under the log while developer's lines are hidden. */
export function hiddenText(n: number): string {
  return `${countText(n)} developer ${n === 1 ? "line" : "lines"} hidden`;
}

/** The line at the log's top once the book let earlier lines go. */
export function droppedText(n: number): string {
  return `${countText(n)} earlier ${n === 1 ? "line" : "lines"} not shown`;
}
