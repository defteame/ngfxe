// SPDX-License-Identifier: MPL-2.0
// What the page says of a phone that failed and of the capture kept from before it (`../../core/types.ts`'s
// `FailureCapture`): how long before the failure it was taken, never a step number or a file, which stand under the
// Snapshots section's *Details*.

/** The name of a capture a failure left. */
export const BEFORE_FAILURE = "Before the failure";

/** What the captures from before a failure are, and which stay (`CAPTURES_KEPT` in the core); `earlier`: some are an
 *  earlier version's, which the count leaves alone. */
export const capturesHint = (earlier: boolean): string =>
  `The phone as it was shortly before it failed. The newest two are kept${earlier ? "; those from an earlier version stay until you delete them" : ""}.`;

/** The notice's title. */
export const PHONE_FAILED = "The phone failed";

/** When a capture was taken, `ms` before the failure by the phone's clock: what comes after *from*. */
export function beforeWords(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 2) return "just before";
  if (s < 90) return `about ${s} seconds before`;
  return `about ${Math.round(s / 60)} minutes before`;
}

/** The notice's line: what can be done about it. */
export const failureHint = (ms: number): string => `You can start it again from ${beforeWords(ms)}.`;
